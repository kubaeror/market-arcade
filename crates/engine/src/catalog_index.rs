//! Compact catalog metadata index derived from the loaded catalog at runtime
//! (rebuilt on snapshot hydration, not persisted).
//!
//! The engine is pure and does not read files, so the world carries the
//! subset of catalog metadata the economy rules need: category/rarity/
//! collection references, container drop tables, base collections and
//! variant float ranges. Display copy and image filenames stay in the server's
//! full [`domain::catalog::Catalog`].

use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use domain::catalog::{BaseItem, Catalog, Container, DropEntry, Sku};
use serde::{Deserialize, Serialize};

/// Per-SKU metadata needed by engine rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct SkuMeta {
    /// Base item id.
    #[serde(default)]
    pub base_id: String,
    /// Category id.
    #[serde(default)]
    pub category: String,
    /// Rarity id.
    #[serde(default)]
    pub rarity: String,
    /// Collection id (from the base item).
    #[serde(default)]
    pub collection: Option<String>,
    /// Whether the SKU is stackable.
    #[serde(default)]
    pub stackable: bool,
    /// `unique_skin_variant` or `stackable`.
    #[serde(default)]
    pub kind: String,
    /// Wear code for unique variants.
    #[serde(default)]
    pub wear: Option<String>,
    /// Edition code for unique variants.
    #[serde(default)]
    pub edition: Option<String>,
    /// Variant min float in micro-units.
    #[serde(default)]
    pub min_float_micro: Option<i64>,
    /// Variant max float in micro-units.
    #[serde(default)]
    pub max_float_micro: Option<i64>,
    /// Liquidity tier (`high`, `medium`, `low`).
    #[serde(default)]
    pub liquidity_tier: String,
    /// Provenance bucket (`none`, `rare`, `premium`).
    #[serde(default)]
    pub provenance_class: String,
    /// Catalog provenance flag.
    #[serde(default)]
    pub provenance_eligible: bool,
    /// Source-provided phase for phased finishes (`Ruby`, `Sapphire`, …).
    #[serde(default)]
    pub phase: Option<String>,
    /// Steam market hash name from the catalog, when available.
    #[serde(default)]
    pub market_hash_name: Option<String>,
    /// Catalog seed price in cents.
    #[serde(default)]
    pub seed_price_cents: i64,
    /// Catalog tags.
    #[serde(default)]
    pub tags: Vec<String>,
    /// Full display name including wear/edition (Batch P campaign views).
    #[serde(default)]
    pub display_name: String,
    /// Catalog image filename (Batch P campaign views).
    #[serde(default)]
    pub image: String,
    /// Whether this SKU is a souvenir-only sticker (never sold or traded).
    #[serde(default)]
    pub souvenir_only: bool,
}

/// Per-base-item metadata needed for trade-ups, grouping and auto-file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BaseMeta {
    /// Base item id.
    #[serde(default)]
    pub id: String,
    /// English base name.
    #[serde(default)]
    pub name: String,
    /// Weapon name for skins.
    #[serde(default)]
    pub weapon: Option<String>,
    /// Base item type (`skin`, `sticker`, `container`, `key`, `collectible`).
    #[serde(default)]
    pub item_type: String,
    /// Container kind / collectible kind when present.
    #[serde(default)]
    pub kind: Option<String>,
    /// Category id.
    #[serde(default)]
    pub category: String,
    /// Rarity id.
    #[serde(default)]
    pub rarity: String,
    /// Collection id when applicable.
    #[serde(default)]
    pub collection: Option<String>,
    /// Source min float in micro-units.
    #[serde(default)]
    pub min_float_micro: Option<i64>,
    /// Source max float in micro-units.
    #[serde(default)]
    pub max_float_micro: Option<i64>,
    /// Whether the base item is stackable.
    #[serde(default)]
    pub stackable: bool,
    /// Provenance bucket.
    #[serde(default)]
    pub provenance_class: String,
    /// Catalog provenance flag.
    #[serde(default)]
    pub provenance_eligible: bool,
    /// Source finish/pattern display name when present.
    #[serde(default)]
    pub pattern: Option<String>,
    /// Source-provided phase for phased finishes (`Ruby`, `Phase 1`, …).
    #[serde(default)]
    pub phase: Option<String>,
    /// Available wear codes (best first).
    #[serde(default)]
    pub wear_available: Vec<String>,
    /// Available edition codes.
    #[serde(default)]
    pub editions_available: Vec<String>,
    /// Whether this base item is a souvenir-only sticker (never sold or traded).
    #[serde(default)]
    pub souvenir_only: bool,
}

/// One compact container drop-table row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct DropRow {
    /// Target base item id.
    #[serde(default)]
    pub target_base_id: String,
    /// Target SKU id.
    #[serde(default)]
    pub target_sku: String,
    /// Target SKU kind.
    #[serde(default)]
    pub target_kind: String,
    /// Target base item type.
    #[serde(default)]
    pub target_type: String,
    /// Target rarity id.
    #[serde(default)]
    pub rarity: String,
    /// Outcome group (rarity id or `rare_special`).
    #[serde(default)]
    pub group: String,
    /// Probability in bps (table sums to 10 000).
    #[serde(default)]
    pub probability_bps: i64,
    /// Whether this is a rare special outcome.
    #[serde(default)]
    pub is_rare_special: bool,
    /// `StatTrak` upgrade chance in bps.
    #[serde(default)]
    pub stat_trak_chance_bps: i64,
    /// `StatTrak` SKU when upgraded.
    #[serde(default)]
    pub stat_trak_sku: Option<String>,
}

impl From<&DropEntry> for DropRow {
    fn from(entry: &DropEntry) -> Self {
        Self {
            target_base_id: entry.target_base_id.clone(),
            target_sku: entry.target_sku.clone(),
            target_kind: entry.target_kind.clone(),
            target_type: entry.target_type.clone(),
            rarity: entry.rarity.clone(),
            group: entry.group.clone(),
            probability_bps: entry.probability_bps,
            is_rare_special: entry.is_rare_special,
            stat_trak_chance_bps: entry.stat_trak_chance_bps,
            stat_trak_sku: entry.stat_trak_sku.clone(),
        }
    }
}

/// Per-container metadata (key requirement and drop table).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct ContainerMeta {
    /// Container id / base id.
    #[serde(default)]
    pub id: String,
    /// Stackable container SKU.
    #[serde(default)]
    pub sku: String,
    /// English name.
    #[serde(default)]
    pub name: String,
    /// Container kind (`case`, `sticker_capsule`, …).
    #[serde(default)]
    pub kind: String,
    /// Whether opening consumes a key.
    #[serde(default)]
    pub requires_key: bool,
    /// Matching key SKU.
    #[serde(default)]
    pub key_sku: Option<String>,
    /// Matching key display name.
    #[serde(default)]
    pub key_name: Option<String>,
    /// `StatTrak` upgrade chance in bps.
    #[serde(default)]
    pub stat_trak_chance_bps: i64,
    /// Drop table rows.
    #[serde(default)]
    pub drop_table: Vec<DropRow>,
}

impl From<&Container> for ContainerMeta {
    fn from(container: &Container) -> Self {
        Self {
            id: container.id.clone(),
            sku: container.sku.clone(),
            name: container.name.clone(),
            kind: container.kind.clone(),
            requires_key: container.requires_key,
            key_sku: container.key_sku.clone(),
            key_name: container.key_name.clone(),
            stat_trak_chance_bps: container.stat_trak_chance_bps,
            drop_table: container.drop_table.iter().map(DropRow::from).collect(),
        }
    }
}

/// Compact catalog index persisted in the world snapshot.
#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct CatalogIndex {
    /// SKU metadata by SKU id.
    #[serde(default)]
    pub skus: BTreeMap<String, SkuMeta>,
    /// Base item metadata by base id.
    #[serde(default)]
    pub bases: BTreeMap<String, BaseMeta>,
    /// Container metadata keyed by container id and by container SKU.
    #[serde(default)]
    pub containers_by_sku: BTreeMap<String, ContainerMeta>,
    /// Containers keyed by container id (base id).
    #[serde(default)]
    pub containers_by_id: BTreeMap<String, ContainerMeta>,
    /// Rarity tier by rarity id.
    #[serde(default)]
    pub rarity_tiers: BTreeMap<String, i64>,
    /// Category display names by category id.
    #[serde(default)]
    pub category_names: BTreeMap<String, String>,
    /// Rarity display names by rarity id.
    #[serde(default)]
    pub rarity_names: BTreeMap<String, String>,
    /// Rarity display colors (`#rrggbb`) by rarity id.
    #[serde(default)]
    pub rarity_colors: BTreeMap<String, String>,
    /// Collection display names by collection id.
    #[serde(default)]
    pub collection_names: BTreeMap<String, String>,
    /// Sorted SKU ids per collection id (derived; never persisted).
    #[serde(default)]
    pub collection_skus: BTreeMap<String, Vec<String>>,
    /// Sorted SKU ids per category id (derived; never persisted).
    #[serde(default)]
    pub category_skus: BTreeMap<String, Vec<String>>,
    /// Sorted SKU ids per edition code (`normal`, `stattrak`, `souvenir`).
    #[serde(default)]
    pub edition_skus: BTreeMap<String, Vec<String>>,
    /// Sorted SKU ids per base item id (derived; never persisted).
    #[serde(default)]
    pub base_skus: BTreeMap<String, Vec<String>>,
    /// Sorted container SKU ids (derived; never persisted).
    #[serde(default)]
    pub container_skus: Vec<String>,
    /// Precomputed trade-up output base ids keyed by
    /// `(is_covert, collection, normalized_tier, stat_trak)`; sorted by base id.
    /// Derived transient index (never persisted).
    #[serde(skip, default)]
    pub trade_up_output_bases: BTreeMap<(bool, Option<String>, i64, bool), Vec<String>>,
    /// Whether all knife/glove bases have no collection (legacy covert pool rule).
    #[serde(skip, default)]
    pub trade_up_blade_collections_missing: bool,
    /// Precomputed `base_id -> [(wear, edition, sku_id)]` variant lookup
    /// (avoids per-lookup key allocations on container EV hot paths).
    #[serde(skip, default)]
    pub variant_skus: BTreeMap<String, Vec<(String, String, String)>>,
    /// Lazily filtered tradable SKUs per category (derived cache; never persisted).
    #[serde(skip, default)]
    pub tradable_category_skus: Arc<OnceLock<BTreeMap<String, Vec<String>>>>,
    /// Lazily filtered tradable SKUs per edition (derived cache; never persisted).
    #[serde(skip, default)]
    pub tradable_edition_skus: Arc<OnceLock<BTreeMap<String, Vec<String>>>>,
    /// Sorted tradable SKU ids across the full catalog (derived cache; never persisted).
    #[serde(skip, default)]
    pub tradable_skus: Arc<[String]>,
    /// Collection ids aligned with `tradable_skus` (derived cache; never persisted).
    #[serde(skip, default)]
    pub tradable_sku_collections: Arc<[Option<String>]>,
    /// Transient cached virtual-stock category baseline for cap/intake passes.
    #[serde(skip, default)]
    pub(crate) vault_virtual_baseline:
        Arc<Mutex<Option<Arc<crate::vault::intake::caps::VaultVirtualBaseline>>>>,
    /// Transient per-base tradability/retail classification cache.
    #[serde(skip, default)]
    pub(crate) base_flags: Arc<HashMap<String, BaseClassFlags>>,
    /// Transient per-SKU tradability lookup cache (derived; never persisted).
    /// Validated only by SKU/base map lengths; see [`Self::sku_is_tradable`].
    #[serde(skip, default)]
    pub(crate) tradable_flags: OnceLock<TradableFlagsCache>,
    /// Cached trade-up output variant/probability plans for the fundamental
    /// anchor path (catalog-only; never persisted).
    #[allow(clippy::type_complexity)]
    #[serde(skip, default)]
    pub(crate) trade_up_output_plans: Arc<
        Mutex<
            HashMap<
                String,
                Vec<(
                    Option<String>,
                    bool,
                    Option<Arc<crate::items::tradeup::TradeUpOutputPlan>>,
                )>,
            >,
        >,
    >,
}

#[derive(Debug, Clone)]
pub(crate) struct TradableFlagsCache {
    sku_len: usize,
    base_len: usize,
    flags: HashMap<String, bool>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BaseClassFlags {
    tradable: bool,
    retail_sellable: bool,
}

impl PartialEq for CatalogIndex {
    fn eq(&self, other: &Self) -> bool {
        self.skus == other.skus
            && self.bases == other.bases
            && self.containers_by_sku == other.containers_by_sku
            && self.containers_by_id == other.containers_by_id
            && self.rarity_tiers == other.rarity_tiers
            && self.category_names == other.category_names
            && self.rarity_names == other.rarity_names
            && self.rarity_colors == other.rarity_colors
            && self.collection_names == other.collection_names
            && self.collection_skus == other.collection_skus
            && self.category_skus == other.category_skus
            && self.edition_skus == other.edition_skus
            && self.base_skus == other.base_skus
            && self.container_skus == other.container_skus
            && self.trade_up_output_bases == other.trade_up_output_bases
            && self.trade_up_blade_collections_missing == other.trade_up_blade_collections_missing
            && self.variant_skus == other.variant_skus
    }
}

impl Eq for CatalogIndex {}

static CATALOG_FALLBACK_SCAN_COUNT: AtomicU64 = AtomicU64::new(0);

/// Deterministic counter of legacy catalog scans executed by trade-up/variant
/// lookups (production paths use precomputed indexes and keep this at zero).
#[must_use]
pub fn catalog_fallback_scan_count() -> u64 {
    CATALOG_FALLBACK_SCAN_COUNT.load(Ordering::Relaxed)
}

/// Resets [`catalog_fallback_scan_count`] (test/diagnostic use only).
pub fn reset_catalog_fallback_scan_count() {
    CATALOG_FALLBACK_SCAN_COUNT.store(0, Ordering::Relaxed);
}

pub(crate) fn record_catalog_fallback_scan() {
    CATALOG_FALLBACK_SCAN_COUNT.fetch_add(1, Ordering::Relaxed);
}

fn source_phases_by_base(catalog: &Catalog) -> BTreeMap<&str, &str> {
    let mut sku_phase_by_base = BTreeMap::new();
    for sku in &catalog.skus {
        if let Some(phase) = sku
            .phase
            .as_deref()
            .map(str::trim)
            .filter(|phase| !phase.is_empty())
        {
            sku_phase_by_base
                .entry(sku.base_id.as_str())
                .or_insert(phase);
        }
    }
    sku_phase_by_base
}

fn base_source_phase<'a>(
    base: &'a BaseItem,
    sku_phase_by_base: &BTreeMap<&str, &'a str>,
) -> Option<String> {
    base.phase
        .as_deref()
        .map(str::trim)
        .filter(|phase| !phase.is_empty())
        .map(str::to_string)
        .or_else(|| {
            sku_phase_by_base
                .get(base.id.as_str())
                .map(|phase| (*phase).to_string())
        })
}

impl CatalogIndex {
    /// Builds the compact index from the full catalog.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub fn from_catalog(catalog: &Catalog) -> Self {
        // Source phases live on skin bases; fall back to the mirrored SKU
        // phase when a legacy/custom catalog only carries it on variants.
        let sku_phase_by_base = source_phases_by_base(catalog);
        let bases: BTreeMap<String, BaseMeta> = catalog
            .base_items
            .iter()
            .map(|base| {
                let phase = base_source_phase(base, &sku_phase_by_base);
                (
                    base.id.clone(),
                    BaseMeta {
                        id: base.id.clone(),
                        name: base.name.clone(),
                        weapon: base.weapon.clone(),
                        item_type: base.item_type.clone(),
                        kind: base.kind.clone(),
                        category: base.category.clone(),
                        rarity: base.rarity.clone(),
                        collection: base.collection.clone(),
                        min_float_micro: base.min_float_micro,
                        max_float_micro: base.max_float_micro,
                        stackable: base.stackable,
                        provenance_class: base.provenance_class.clone(),
                        provenance_eligible: base.provenance_eligible,
                        pattern: base.pattern.clone(),
                        phase,
                        wear_available: base.wear_available.clone(),
                        editions_available: base.editions_available.clone(),
                        souvenir_only: base.souvenir_only,
                    },
                )
            })
            .collect();
        let skus: BTreeMap<String, SkuMeta> = catalog
            .skus
            .iter()
            .map(|sku| (sku.id.clone(), Self::sku_meta(sku, &bases)))
            .collect();
        let containers_by_sku: BTreeMap<String, ContainerMeta> = catalog
            .containers
            .iter()
            .map(|container| (container.sku.clone(), ContainerMeta::from(container)))
            .collect();
        let containers_by_id: BTreeMap<String, ContainerMeta> = catalog
            .containers
            .iter()
            .map(|container| (container.id.clone(), ContainerMeta::from(container)))
            .collect();
        let rarity_tiers = catalog
            .rarities
            .iter()
            .map(|rarity| (rarity.id.clone(), rarity.tier))
            .collect();
        let category_names = catalog
            .categories
            .iter()
            .map(|category| (category.id.clone(), category.name.clone()))
            .collect();
        let rarity_names = catalog
            .rarities
            .iter()
            .map(|rarity| (rarity.id.clone(), rarity.name.clone()))
            .collect();
        let rarity_colors = catalog
            .rarities
            .iter()
            .map(|rarity| (rarity.id.clone(), rarity.color.clone()))
            .collect();
        let collection_names = catalog
            .collections
            .iter()
            .map(|collection| (collection.id.clone(), collection.name.clone()))
            .collect();
        let mut collection_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut category_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut edition_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut base_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
        for (sku_id, meta) in &skus {
            base_skus
                .entry(meta.base_id.clone())
                .or_default()
                .push(sku_id.clone());
            category_skus
                .entry(meta.category.clone())
                .or_default()
                .push(sku_id.clone());
            if let Some(collection) = &meta.collection {
                collection_skus
                    .entry(collection.clone())
                    .or_default()
                    .push(sku_id.clone());
            }
            if let Some(edition) = &meta.edition {
                edition_skus
                    .entry(edition.clone())
                    .or_default()
                    .push(sku_id.clone());
            }
        }
        let container_skus: Vec<String> = containers_by_sku.keys().cloned().collect();
        let base_flags: HashMap<String, BaseClassFlags> = bases
            .iter()
            .map(|(base_id, base)| {
                (
                    base_id.clone(),
                    BaseClassFlags {
                        tradable: domain::catalog::is_tradable_classification(
                            &base.item_type,
                            base.kind.as_deref(),
                            &base.category,
                            base.souvenir_only,
                        ),
                        retail_sellable: domain::catalog::is_retail_sellable_classification(
                            &base.item_type,
                            base.kind.as_deref(),
                            &base.category,
                            base.souvenir_only,
                        ),
                    },
                )
            })
            .collect();
        let mut index = Self {
            skus,
            bases,
            containers_by_sku,
            containers_by_id,
            rarity_tiers,
            category_names,
            rarity_names,
            rarity_colors,
            collection_names,
            collection_skus,
            category_skus,
            edition_skus,
            base_skus,
            container_skus,
            trade_up_output_bases: BTreeMap::new(),
            trade_up_blade_collections_missing: false,
            variant_skus: BTreeMap::new(),
            tradable_category_skus: Arc::new(OnceLock::new()),
            tradable_edition_skus: Arc::new(OnceLock::new()),
            tradable_skus: Arc::from([]),
            tradable_sku_collections: Arc::from([]),
            vault_virtual_baseline: Arc::new(Mutex::new(None)),
            base_flags: Arc::new(base_flags),
            tradable_flags: OnceLock::new(),
            trade_up_output_plans: Arc::new(Mutex::new(HashMap::new())),
        };
        let mut tradable_category_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut tradable_edition_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut tradable_skus: Vec<String> = Vec::new();
        let mut tradable_sku_collections: Vec<Option<String>> = Vec::new();
        for (sku_id, meta) in &index.skus {
            if !index.sku_meta_is_tradable(meta) {
                continue;
            }
            tradable_skus.push(sku_id.clone());
            tradable_sku_collections.push(meta.collection.clone());
            tradable_category_skus
                .entry(meta.category.clone())
                .or_default()
                .push(sku_id.clone());
            if let Some(edition) = &meta.edition {
                tradable_edition_skus
                    .entry(edition.clone())
                    .or_default()
                    .push(sku_id.clone());
            }
        }
        index.tradable_category_skus = Arc::new(OnceLock::from(tradable_category_skus));
        index.tradable_edition_skus = Arc::new(OnceLock::from(tradable_edition_skus));
        index.tradable_skus = Arc::from(tradable_skus);
        index.tradable_sku_collections = Arc::from(tradable_sku_collections);
        index.rebuild_derived_lookup_indexes();
        index
    }

    /// Builds the transient trade-up output pool and variant lookup indexes.
    pub fn rebuild_derived_lookup_indexes(&mut self) {
        let blade_collections_missing = self
            .bases
            .values()
            .filter(|base| base.category == "knives" || base.category == "gloves")
            .all(|base| base.collection.is_none());
        self.trade_up_blade_collections_missing = blade_collections_missing;
        let mut trade_up_output_bases: BTreeMap<(bool, Option<String>, i64, bool), Vec<String>> =
            BTreeMap::new();
        for base in self.bases.values() {
            if base.min_float_micro.is_none() || base.max_float_micro.is_none() {
                continue;
            }
            if base.item_type != "skin" {
                continue;
            }
            let is_blade = base.category == "knives" || base.category == "gloves";
            if is_blade {
                for stat_trak in [false, true] {
                    if stat_trak && base.category == "gloves" {
                        continue;
                    }
                    let edition = if stat_trak { "stattrak" } else { "normal" };
                    if !base.editions_available.iter().any(|value| value == edition) {
                        continue;
                    }
                    let collection_key = if blade_collections_missing {
                        None
                    } else {
                        base.collection.clone()
                    };
                    trade_up_output_bases
                        .entry((true, collection_key, 0, stat_trak))
                        .or_default()
                        .push(base.id.clone());
                }
            } else {
                let Some(tier) = self.rarity_tiers.get(&base.rarity).copied() else {
                    continue;
                };
                for stat_trak in [false, true] {
                    let edition = if stat_trak { "stattrak" } else { "normal" };
                    if !base.editions_available.iter().any(|value| value == edition) {
                        continue;
                    }
                    trade_up_output_bases
                        .entry((false, base.collection.clone(), tier, stat_trak))
                        .or_default()
                        .push(base.id.clone());
                }
            }
        }
        self.trade_up_output_bases = trade_up_output_bases;
        let mut variant_skus: BTreeMap<String, Vec<(String, String, String)>> = BTreeMap::new();
        for (sku_id, meta) in &self.skus {
            if let (Some(wear), Some(edition)) = (meta.wear.as_deref(), meta.edition.as_deref()) {
                let variants = variant_skus.entry(meta.base_id.clone()).or_default();
                if !variants.iter().any(|(existing_wear, existing_edition, _)| {
                    existing_wear == wear && existing_edition == edition
                }) {
                    variants.push((wear.to_string(), edition.to_string(), sku_id.clone()));
                }
            }
        }
        self.variant_skus = variant_skus;
    }

    /// Precomputed sorted trade-up output base ids for one pool key.
    #[must_use]
    pub fn trade_up_output_base_ids(
        &self,
        is_covert: bool,
        collection: Option<&str>,
        tier: i64,
        stat_trak: bool,
    ) -> &[String] {
        let collection_key = if is_covert && self.trade_up_blade_collections_missing {
            None
        } else {
            collection.map(str::to_string)
        };
        let tier_key = if is_covert { 0 } else { tier };
        self.trade_up_output_bases
            .get(&(is_covert, collection_key, tier_key, stat_trak))
            .map_or(&[], Vec::as_slice)
    }

    fn sku_meta(sku: &Sku, bases: &BTreeMap<String, BaseMeta>) -> SkuMeta {
        let base = bases.get(&sku.base_id);
        let collection = base.and_then(|base| base.collection.clone());
        let souvenir_only = base.is_some_and(|base| base.souvenir_only)
            || sku.tags.iter().any(|tag| tag == "souvenir_only");
        SkuMeta {
            base_id: sku.base_id.clone(),
            category: sku.category.clone(),
            rarity: sku.rarity.clone(),
            collection,
            stackable: sku.stackable,
            kind: sku.kind.clone(),
            wear: sku.wear.clone(),
            edition: sku.edition.clone(),
            min_float_micro: sku.min_float_micro,
            max_float_micro: sku.max_float_micro,
            liquidity_tier: sku.liquidity_tier.clone(),
            provenance_class: sku.provenance_class.clone(),
            provenance_eligible: sku.provenance_eligible,
            phase: sku.phase.clone(),
            market_hash_name: sku.market_hash_name.clone(),
            seed_price_cents: sku.seed_price_cents,
            tags: sku.tags.clone(),
            display_name: sku.display_name.clone(),
            image: sku.image.clone(),
            souvenir_only,
        }
    }

    /// Backfills display metadata missing from older snapshots.
    #[allow(clippy::too_many_lines)]
    pub fn backfill_display_metadata(&mut self, catalog: &Catalog) {
        let missing = self
            .skus
            .values()
            .any(|meta| meta.display_name.is_empty() || meta.image.is_empty());
        if missing {
            for sku in &catalog.skus {
                if let Some(meta) = self.skus.get_mut(&sku.id) {
                    if meta.display_name.is_empty() {
                        meta.display_name.clone_from(&sku.display_name);
                    }
                    if meta.image.is_empty() {
                        meta.image.clone_from(&sku.image);
                    }
                }
            }
        }
        for base in &catalog.base_items {
            if base.souvenir_only
                && let Some(meta) = self.bases.get_mut(&base.id)
            {
                meta.souvenir_only = true;
            }
        }
        for sku in &catalog.skus {
            let base_souvenir = self
                .bases
                .get(&sku.base_id)
                .is_some_and(|base| base.souvenir_only);
            if (base_souvenir || sku.tags.iter().any(|tag| tag == "souvenir_only"))
                && let Some(meta) = self.skus.get_mut(&sku.id)
            {
                meta.souvenir_only = true;
            }
        }
        if self.category_names.is_empty() {
            self.category_names = catalog
                .categories
                .iter()
                .map(|category| (category.id.clone(), category.name.clone()))
                .collect();
        }
        if self.rarity_names.is_empty() {
            self.rarity_names = catalog
                .rarities
                .iter()
                .map(|rarity| (rarity.id.clone(), rarity.name.clone()))
                .collect();
        }
        if self.rarity_colors.is_empty() {
            self.rarity_colors = catalog
                .rarities
                .iter()
                .map(|rarity| (rarity.id.clone(), rarity.color.clone()))
                .collect();
        }
        if self.collection_names.is_empty() {
            self.collection_names = catalog
                .collections
                .iter()
                .map(|collection| (collection.id.clone(), collection.name.clone()))
                .collect();
        }
        if self.collection_skus.is_empty()
            || self.category_skus.is_empty()
            || self.edition_skus.is_empty()
            || self.base_skus.is_empty()
            || self.container_skus.is_empty()
        {
            let mut collection_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut category_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut edition_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
            let mut base_skus: BTreeMap<String, Vec<String>> = BTreeMap::new();
            for (sku_id, meta) in &self.skus {
                base_skus
                    .entry(meta.base_id.clone())
                    .or_default()
                    .push(sku_id.clone());
                category_skus
                    .entry(meta.category.clone())
                    .or_default()
                    .push(sku_id.clone());
                if let Some(collection) = &meta.collection {
                    collection_skus
                        .entry(collection.clone())
                        .or_default()
                        .push(sku_id.clone());
                }
                if let Some(edition) = &meta.edition {
                    edition_skus
                        .entry(edition.clone())
                        .or_default()
                        .push(sku_id.clone());
                }
            }
            self.collection_skus = collection_skus;
            self.category_skus = category_skus;
            self.edition_skus = edition_skus;
            self.base_skus = base_skus;
            self.container_skus = self.containers_by_sku.keys().cloned().collect();
        }
        if self.trade_up_output_bases.is_empty() || self.variant_skus.is_empty() {
            self.rebuild_derived_lookup_indexes();
        }
    }

    /// Sorted SKU ids belonging to `collection`.
    #[must_use]
    pub fn skus_in_collection(&self, collection: &str) -> &[String] {
        self.collection_skus
            .get(collection)
            .map_or(&[], Vec::as_slice)
    }

    /// Sorted SKU ids belonging to `category`.
    #[must_use]
    pub fn skus_in_category(&self, category: &str) -> &[String] {
        self.category_skus.get(category).map_or(&[], Vec::as_slice)
    }

    /// Sorted SKU ids matching `edition` (`normal`, `stattrak`, `souvenir`).
    #[must_use]
    pub fn skus_in_edition(&self, edition: &str) -> &[String] {
        self.edition_skus.get(edition).map_or(&[], Vec::as_slice)
    }

    /// Invalidates the cached virtual-stock baseline after seed/tier changes.
    pub(crate) fn invalidate_vault_virtual_baseline(&self) {
        let mut guard = self
            .vault_virtual_baseline
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        *guard = None;
    }

    /// Sorted tradable SKU ids belonging to `category` (cached lazily).
    #[must_use]
    pub fn tradable_skus_in_category(&self, category: &str) -> &[String] {
        let map = self.tradable_category_skus.get_or_init(|| {
            self.category_skus
                .iter()
                .map(|(category, skus)| {
                    (
                        category.clone(),
                        skus.iter()
                            .filter(|sku| self.sku_is_tradable(sku))
                            .cloned()
                            .collect(),
                    )
                })
                .collect()
        });
        map.get(category).map_or(&[], Vec::as_slice)
    }

    /// Sorted tradable SKU ids matching `edition` (cached lazily).
    #[must_use]
    pub fn tradable_skus_in_edition(&self, edition: &str) -> &[String] {
        let map = self.tradable_edition_skus.get_or_init(|| {
            self.edition_skus
                .iter()
                .map(|(edition, skus)| {
                    (
                        edition.clone(),
                        skus.iter()
                            .filter(|sku| self.sku_is_tradable(sku))
                            .cloned()
                            .collect(),
                    )
                })
                .collect()
        });
        map.get(edition).map_or(&[], Vec::as_slice)
    }

    /// Sorted SKU ids belonging to `base_id` (all wear/edition variants).
    #[must_use]
    pub fn skus_for_base(&self, base_id: &str) -> &[String] {
        self.base_skus.get(base_id).map_or(&[], Vec::as_slice)
    }

    /// Sorted container SKU ids.
    #[must_use]
    pub fn container_sku_ids(&self) -> &[String] {
        &self.container_skus
    }

    /// Metadata for a SKU.
    #[must_use]
    pub fn sku(&self, sku: &str) -> Option<&SkuMeta> {
        self.skus.get(sku)
    }

    /// Metadata for a base item.
    #[must_use]
    pub fn base(&self, base_id: &str) -> Option<&BaseMeta> {
        self.bases.get(base_id)
    }

    /// Resolves the catalog display name for a SKU, base id or container id.
    ///
    /// Prefers the exact SKU display name, then container/base metadata so
    /// preview/history DTOs can expose a real name without falling back to the
    /// raw identifier. Returns `None` when the catalog has no usable name.
    #[must_use]
    pub fn display_name_for_sku(&self, sku: &str) -> Option<String> {
        let trimmed = sku.trim();
        if trimmed.is_empty() {
            return None;
        }
        if let Some(meta) = self.skus.get(trimmed) {
            let name = meta.display_name.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
            if let Some(base) = self.bases.get(&meta.base_id) {
                let name = base.name.trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
        if let Some(container) = self.containers_by_sku.get(trimmed) {
            let name = container.name.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
        if let Some(base) = self.bases.get(trimmed) {
            let name = base.name.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
        if let Some(container) = self.containers_by_id.get(trimmed) {
            let name = container.name.trim();
            if !name.is_empty() {
                return Some(name.to_string());
            }
        }
        if let Some(stripped) = trimmed.strip_suffix("_stack") {
            if let Some(base) = self.bases.get(stripped) {
                let name = base.name.trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
            if let Some(container) = self.containers_by_id.get(stripped) {
                let name = container.name.trim();
                if !name.is_empty() {
                    return Some(name.to_string());
                }
            }
        }
        None
    }

    /// Whether a base item id is known and tradable. Unknown ids return
    /// `false`.
    #[must_use]
    pub fn base_is_tradable(&self, base_id: &str) -> bool {
        self.bases.get(base_id).is_some_and(|base| {
            domain::catalog::is_tradable_classification(
                &base.item_type,
                base.kind.as_deref(),
                &base.category,
                base.souvenir_only,
            )
        })
    }

    /// Whether a SKU id is known and tradable. Unknown ids return `false`.
    ///
    /// Uses a lazily built per-SKU flag map. If the catalog SKU/base map
    /// lengths change after warm-up, the cached map is bypassed and the result
    /// is recomputed instead of serving stale flags. Direct in-place edits of
    /// an existing [`SkuMeta`]/[`BaseMeta`] without a length change after
    /// warm-up are not supported (production catalogs are immutable behind
    /// `Arc`).
    #[must_use]
    pub fn sku_is_tradable(&self, sku: &str) -> bool {
        let cache = self.tradable_flags.get_or_init(|| TradableFlagsCache {
            sku_len: self.skus.len(),
            base_len: self.bases.len(),
            flags: self
                .skus
                .iter()
                .map(|(sku_id, meta)| (sku_id.clone(), self.sku_meta_is_tradable(meta)))
                .collect(),
        });
        if cache.sku_len != self.skus.len() || cache.base_len != self.bases.len() {
            let Some(meta) = self.sku(sku) else {
                return false;
            };
            return self.sku_meta_is_tradable(meta);
        }
        cache.flags.get(sku).copied().unwrap_or(false)
    }

    /// Whether known SKU metadata is tradable (caller already has `meta`).
    #[must_use]
    pub fn sku_meta_is_tradable(&self, meta: &SkuMeta) -> bool {
        if let Some(flags) = self.base_flags.get(&meta.base_id) {
            return flags.tradable && !meta.souvenir_only;
        }
        match self.bases.get(&meta.base_id) {
            Some(base) => domain::catalog::is_tradable_classification(
                &base.item_type,
                base.kind.as_deref(),
                &base.category,
                meta.souvenir_only || base.souvenir_only,
            ),
            None => domain::catalog::is_tradable_classification(
                "",
                None,
                &meta.category,
                Self::meta_is_souvenir_only(meta),
            ),
        }
    }

    /// Whether a SKU id is known and sellable from Vault retail (ordinary
    /// tradable items plus keys; collectibles and souvenir-only stickers are
    /// hidden).
    #[must_use]
    pub fn sku_is_retail_sellable(&self, sku: &str) -> bool {
        let Some(meta) = self.sku(sku) else {
            return false;
        };
        self.sku_meta_is_retail_sellable(meta)
    }

    /// Whether a SKU metadata entry is sellable from Vault retail. Used by
    /// catalog-wide cap accounting to share the exact classification rule.
    #[must_use]
    pub fn sku_meta_is_retail_sellable(&self, meta: &SkuMeta) -> bool {
        if let Some(flags) = self.base_flags.get(&meta.base_id) {
            return flags.retail_sellable && !meta.souvenir_only;
        }
        match self.bases.get(&meta.base_id) {
            Some(base) => domain::catalog::is_retail_sellable_classification(
                &base.item_type,
                base.kind.as_deref(),
                &base.category,
                meta.souvenir_only || base.souvenir_only,
            ),
            None => domain::catalog::is_retail_sellable_classification(
                "",
                None,
                &meta.category,
                Self::meta_is_souvenir_only(meta),
            ),
        }
    }

    /// Whether a SKU id is a souvenir-only sticker (never eligible for game
    /// pools, prizes, favorites or trading).
    #[must_use]
    pub fn sku_is_souvenir_only(&self, sku: &str) -> bool {
        self.skus.get(sku).is_some_and(|meta| {
            Self::meta_is_souvenir_only(meta)
                || self
                    .bases
                    .get(&meta.base_id)
                    .is_some_and(|base| base.souvenir_only)
        })
    }

    fn meta_is_souvenir_only(meta: &SkuMeta) -> bool {
        meta.souvenir_only || meta.tags.iter().any(|tag| tag == "souvenir_only")
    }

    /// Container metadata by container SKU.
    #[must_use]
    pub fn container_by_sku(&self, sku: &str) -> Option<&ContainerMeta> {
        self.containers_by_sku.get(sku)
    }

    /// Container metadata by container id.
    #[must_use]
    pub fn container_by_id(&self, id: &str) -> Option<&ContainerMeta> {
        self.containers_by_id.get(id)
    }

    /// Rarity tier lookup.
    #[must_use]
    pub fn rarity_tier(&self, rarity: &str) -> Option<i64> {
        self.rarity_tiers.get(rarity).copied()
    }

    /// Rarity tier for one SKU metadata entry (`0` when unknown).
    #[must_use]
    pub fn sku_rarity_tier(&self, meta: &SkuMeta) -> i64 {
        self.rarity_tier(&meta.rarity)
            .or_else(|| domain::catalog::rarity_tier(&meta.rarity))
            .unwrap_or(0)
    }

    /// Category display name lookup.
    #[must_use]
    pub fn category_name(&self, category: &str) -> Option<&str> {
        self.category_names.get(category).map(String::as_str)
    }

    /// Rarity display name lookup.
    #[must_use]
    pub fn rarity_name(&self, rarity: &str) -> Option<&str> {
        self.rarity_names.get(rarity).map(String::as_str)
    }

    /// Rarity display color lookup.
    #[must_use]
    pub fn rarity_color(&self, rarity: &str) -> Option<&str> {
        self.rarity_colors.get(rarity).map(String::as_str)
    }

    /// Collection display name lookup.
    #[must_use]
    pub fn collection_name(&self, collection: &str) -> Option<&str> {
        self.collection_names.get(collection).map(String::as_str)
    }

    /// Finds a SKU id for `(base_id, wear, edition)` via the precomputed
    /// variant index (with a bounded per-base fallback for hand-built test
    /// catalogs lacking derived indexes).
    #[must_use]
    pub fn variant_sku(&self, base_id: &str, wear: &str, edition: &str) -> Option<&str> {
        if !self.variant_skus.is_empty() {
            return self.variant_skus.get(base_id).and_then(|variants| {
                variants
                    .iter()
                    .find_map(|(existing_wear, existing_edition, sku)| {
                        (existing_wear == wear && existing_edition == edition)
                            .then_some(sku.as_str())
                    })
            });
        }
        if self.skus.is_empty() {
            return None;
        }
        if let Some(sku) = self.skus_for_base(base_id).iter().find(|sku_id| {
            self.skus.get(*sku_id).is_some_and(|meta| {
                meta.wear.as_deref() == Some(wear) && meta.edition.as_deref() == Some(edition)
            })
        }) {
            return Some(sku.as_str());
        }
        record_catalog_fallback_scan();
        self.skus
            .iter()
            .find(|(_, meta)| {
                meta.base_id == base_id
                    && meta.wear.as_deref() == Some(wear)
                    && meta.edition.as_deref() == Some(edition)
            })
            .map(|(id, _)| id.as_str())
    }
}

#[cfg(test)]
mod tests {
    use super::{CatalogIndex, SkuMeta};
    use std::collections::BTreeMap;

    #[test]
    fn sku_rarity_tier_prefers_catalog_map_and_falls_back_to_domain_parity() {
        let meta = SkuMeta {
            rarity: "rarity_ancient_weapon".to_string(),
            ..SkuMeta::default()
        };
        let empty = CatalogIndex::default();
        let domain_tier = domain::catalog::rarity_tier(&meta.rarity).expect("domain rarity tier");
        assert_eq!(domain_tier, 6);
        assert_eq!(empty.sku_rarity_tier(&meta), domain_tier);

        let custom = CatalogIndex {
            rarity_tiers: BTreeMap::from([("rarity_ancient_weapon".to_string(), 42)]),
            ..CatalogIndex::default()
        };
        assert_eq!(
            custom.sku_rarity_tier(&meta),
            42,
            "catalog rarity map takes precedence over the domain fallback"
        );

        let unknown = SkuMeta {
            rarity: "custom_unknown_rarity".to_string(),
            ..SkuMeta::default()
        };
        assert_eq!(domain::catalog::rarity_tier(&unknown.rarity), None);
        assert_eq!(empty.sku_rarity_tier(&unknown), 0);
    }
}
