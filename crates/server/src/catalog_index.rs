//! Immutable catalog lookup index shared by public read routes.
//!
//! Built once from the parsed [`Catalog`] stored in [`AppState`]; the catalog
//! and its index are immutable for the process lifetime (an operator world
//! reset replaces only the world, not the catalog). If the server ever swaps
//! `AppState::catalog`, both the catalog and this index must be rebuilt
//! together.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use domain::catalog::{BaseItem, Catalog, Category, Rarity, Sku};

use crate::state::AppState;

/// One base item that belongs to a collection, precomputed once from the
/// immutable catalog so collection reads do not rescan all base items.
#[derive(Debug, Clone)]
pub(crate) struct CollectionCatalogItem {
    /// Base item id.
    pub(crate) base_id: String,
    /// Base item display name.
    pub(crate) name: String,
    /// Base item type (`skin`, `sticker`, `container`, …).
    pub(crate) item_type: String,
    /// Category id.
    pub(crate) category: String,
    /// Rarity id.
    pub(crate) rarity: String,
    /// Rarity display name.
    pub(crate) rarity_name: String,
    /// Rarity `#rrggbb` color.
    pub(crate) rarity_color: String,
    /// Image filename under `/images/`.
    pub(crate) image: String,
    /// Rarity sort tier (higher is rarer).
    pub(crate) rarity_tier: i64,
}

/// One category bucket inside a collection.
#[derive(Debug, Clone)]
pub(crate) struct CollectionCatalogCategory {
    /// Category id.
    pub(crate) category: String,
    /// Category display name.
    pub(crate) category_name: String,
    /// Number of base items in this category.
    pub(crate) count: usize,
}

/// Immutable collection metadata with its base-item members precomputed.
#[derive(Debug, Clone)]
pub(crate) struct CollectionCatalogEntry {
    /// Collection id.
    pub(crate) id: String,
    /// Collection display name.
    pub(crate) name: String,
    /// Release date (`YYYY-MM-DD`) when known.
    pub(crate) release_date: Option<String>,
    /// All member base items in deterministic detail order.
    pub(crate) items: Vec<CollectionCatalogItem>,
    /// Up to four representative preview items (rarest first).
    pub(crate) preview_items: Vec<CollectionCatalogItem>,
    /// Category breakdown in catalog display order.
    pub(crate) categories: Vec<CollectionCatalogCategory>,
}

/// Precomputed collection membership for one base item. Collection progress
/// can then be derived from owned base ids without rescanning every
/// collection item.
#[derive(Debug, Clone, Copy)]
pub(crate) struct BaseCollectionRef {
    /// Index into [`CatalogIndex::collection_catalog`].
    pub(crate) collection_index: usize,
    /// Total member base items in that non-empty collection.
    pub(crate) total_items: usize,
}

/// Precomputed `BTreeMap` indexes over one immutable [`Catalog`].
pub(crate) struct CatalogIndex {
    catalog: Arc<Catalog>,
    bases: BTreeMap<String, usize>,
    rarities: BTreeMap<String, usize>,
    collections: BTreeMap<String, usize>,
    categories: BTreeMap<String, usize>,
    skus: BTreeMap<String, usize>,
    collection_catalog: Vec<CollectionCatalogEntry>,
    collection_catalog_by_id: BTreeMap<String, usize>,
    base_collections: BTreeMap<String, Vec<BaseCollectionRef>>,
}

#[allow(clippy::too_many_lines)]
fn build_collection_catalog(catalog: &Catalog) -> Vec<CollectionCatalogEntry> {
    let category_info: BTreeMap<&str, &Category> = catalog
        .categories
        .iter()
        .map(|category| (category.id.as_str(), category))
        .collect();
    let rarity_info: BTreeMap<&str, &Rarity> = catalog
        .rarities
        .iter()
        .map(|rarity| (rarity.id.as_str(), rarity))
        .collect();
    let base_by_id: BTreeMap<&str, &BaseItem> = catalog
        .base_items
        .iter()
        .map(|base| (base.id.as_str(), base))
        .collect();
    let collection_ids: BTreeSet<&str> = catalog
        .collections
        .iter()
        .map(|collection| collection.id.as_str())
        .collect();
    let has_explicit_membership = catalog
        .collections
        .iter()
        .any(|collection| !collection.contains_base_ids.is_empty())
        || catalog
            .base_items
            .iter()
            .any(|base| !base.collections.is_empty());
    let mut by_collection: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
    if has_explicit_membership {
        for collection in &catalog.collections {
            let members = by_collection.entry(collection.id.as_str()).or_default();
            for base_id in &collection.contains_base_ids {
                if base_by_id.contains_key(base_id.as_str()) {
                    members.insert(base_id.as_str());
                }
            }
        }
        for base in &catalog.base_items {
            for collection_id in &base.collections {
                if collection_ids.contains(collection_id.as_str()) {
                    by_collection
                        .entry(collection_id.as_str())
                        .or_default()
                        .insert(base.id.as_str());
                }
            }
        }
    } else {
        // Older catalogs only carry the primary `BaseItem.collection` link.
        for base in &catalog.base_items {
            if let Some(collection) = base.collection.as_deref()
                && collection_ids.contains(collection)
            {
                by_collection
                    .entry(collection)
                    .or_default()
                    .insert(base.id.as_str());
            }
        }
    }
    catalog
        .collections
        .iter()
        .map(|collection| {
            let mut items: Vec<CollectionCatalogItem> = by_collection
                .remove(collection.id.as_str())
                .unwrap_or_default()
                .into_iter()
                .filter_map(|base_id| {
                    let base = base_by_id.get(base_id).copied()?;
                    let rarity = rarity_info.get(base.rarity.as_str()).copied();
                    Some(CollectionCatalogItem {
                        base_id: base.id.clone(),
                        name: base.name.clone(),
                        item_type: base.item_type.clone(),
                        category: base.category.clone(),
                        rarity: base.rarity.clone(),
                        rarity_name: rarity
                            .map_or_else(|| base.rarity.clone(), |entry| entry.name.clone()),
                        rarity_color: rarity
                            .map_or_else(|| "#8b8b8b".to_string(), |entry| entry.color.clone()),
                        image: base.image.clone(),
                        rarity_tier: rarity.map_or(0, |entry| entry.tier),
                    })
                })
                .collect();
            items.sort_by(|a, b| {
                let a_order = category_info
                    .get(a.category.as_str())
                    .map_or(u32::MAX, |category| category.order);
                let b_order = category_info
                    .get(b.category.as_str())
                    .map_or(u32::MAX, |category| category.order);
                a_order
                    .cmp(&b_order)
                    .then_with(|| b.rarity_tier.cmp(&a.rarity_tier))
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.base_id.cmp(&b.base_id))
            });
            let mut preview_items = items.clone();
            preview_items.sort_by(|a, b| {
                b.rarity_tier
                    .cmp(&a.rarity_tier)
                    .then_with(|| a.name.cmp(&b.name))
                    .then_with(|| a.base_id.cmp(&b.base_id))
            });
            preview_items.truncate(4);
            let mut category_counts: BTreeMap<&str, usize> = BTreeMap::new();
            for item in &items {
                *category_counts.entry(item.category.as_str()).or_insert(0) += 1;
            }
            let mut categories = Vec::with_capacity(category_counts.len());
            for category in &catalog.categories {
                if let Some(count) = category_counts.remove(category.id.as_str()) {
                    categories.push(CollectionCatalogCategory {
                        category: category.id.clone(),
                        category_name: category.name.clone(),
                        count,
                    });
                }
            }
            for (category, count) in category_counts {
                categories.push(CollectionCatalogCategory {
                    category_name: category_info
                        .get(category)
                        .map_or_else(|| category.to_string(), |meta| meta.name.clone()),
                    category: category.to_string(),
                    count,
                });
            }
            CollectionCatalogEntry {
                id: collection.id.clone(),
                name: collection.name.clone(),
                release_date: collection.release_date.clone(),
                items,
                preview_items,
                categories,
            }
        })
        .collect()
}

fn build_base_collections(
    collection_catalog: &[CollectionCatalogEntry],
) -> BTreeMap<String, Vec<BaseCollectionRef>> {
    let mut map: BTreeMap<String, Vec<BaseCollectionRef>> = BTreeMap::new();
    for (collection_index, entry) in collection_catalog.iter().enumerate() {
        if entry.items.is_empty() {
            continue;
        }
        let total_items = entry.items.len();
        for item in &entry.items {
            map.entry(item.base_id.clone())
                .or_default()
                .push(BaseCollectionRef {
                    collection_index,
                    total_items,
                });
        }
    }
    map
}

impl CatalogIndex {
    /// Builds all lookup maps once for `catalog`.
    pub(crate) fn new(catalog: Arc<Catalog>) -> Self {
        let bases = catalog
            .base_items
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id.clone(), index))
            .collect();
        let rarities = catalog
            .rarities
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id.clone(), index))
            .collect();
        let collections = catalog
            .collections
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id.clone(), index))
            .collect();
        let categories = catalog
            .categories
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id.clone(), index))
            .collect();
        let skus = catalog
            .skus
            .iter()
            .enumerate()
            .map(|(index, item)| (item.id.clone(), index))
            .collect();
        let collection_catalog = build_collection_catalog(&catalog);
        let collection_catalog_by_id = collection_catalog
            .iter()
            .enumerate()
            .map(|(index, entry)| (entry.id.clone(), index))
            .collect();
        let base_collections = build_base_collections(&collection_catalog);
        Self {
            catalog,
            bases,
            rarities,
            collections,
            categories,
            skus,
            collection_catalog,
            collection_catalog_by_id,
            base_collections,
        }
    }

    /// Shared catalog backing this index.
    pub(crate) fn catalog_arc(&self) -> &Arc<Catalog> {
        &self.catalog
    }

    /// SKU metadata by id.
    pub(crate) fn sku(&self, id: &str) -> Option<&Sku> {
        self.skus
            .get(id)
            .and_then(|index| self.catalog.skus.get(*index))
    }

    /// Base item metadata by id.
    pub(crate) fn base(&self, id: &str) -> Option<&BaseItem> {
        self.bases
            .get(id)
            .and_then(|index| self.catalog.base_items.get(*index))
    }

    /// Category metadata by id.
    pub(crate) fn category(&self, id: &str) -> Option<&Category> {
        self.categories
            .get(id)
            .and_then(|index| self.catalog.categories.get(*index))
    }

    /// Rarity metadata by id.
    pub(crate) fn rarity(&self, id: &str) -> Option<&Rarity> {
        self.rarities
            .get(id)
            .and_then(|index| self.catalog.rarities.get(*index))
    }

    /// Collection display name by id.
    pub(crate) fn collection_name(&self, id: &str) -> Option<&str> {
        self.collections
            .get(id)
            .and_then(|index| self.catalog.collections.get(*index))
            .map(|collection| collection.name.as_str())
    }

    /// Precomputed collection metadata and member base items.
    pub(crate) fn collection_catalog(&self) -> &[CollectionCatalogEntry] {
        &self.collection_catalog
    }

    /// Whether a base item belongs to at least one catalog collection.
    pub(crate) fn has_collection_membership(&self, base_id: &str) -> bool {
        self.base_collections.contains_key(base_id)
    }

    /// Precomputed collection entry by id.
    pub(crate) fn collection_entry(&self, id: &str) -> Option<&CollectionCatalogEntry> {
        self.collection_catalog_by_id
            .get(id)
            .and_then(|index| self.collection_catalog.get(*index))
    }

    /// Derives `(started_collections, completed_collections)` from a set of
    /// owned base ids using precomputed base -> collection metadata. Empty
    /// catalog collections are never counted as started or completed.
    pub(crate) fn collection_progress_for_bases(
        &self,
        owned_bases: &BTreeSet<String>,
    ) -> (usize, usize) {
        if owned_bases.is_empty() {
            return (0, 0);
        }
        let mut owned_by_collection: BTreeMap<usize, (usize, usize)> = BTreeMap::new();
        for base_id in owned_bases {
            let Some(memberships) = self.base_collections.get(base_id.as_str()) else {
                continue;
            };
            for meta in memberships {
                let entry = owned_by_collection
                    .entry(meta.collection_index)
                    .or_insert((0, meta.total_items));
                entry.0 = entry.0.saturating_add(1);
            }
        }
        let mut started = 0usize;
        let mut completed = 0usize;
        for (owned, total) in owned_by_collection.into_values() {
            if total == 0 {
                continue;
            }
            started += 1;
            if owned >= total {
                completed += 1;
            }
        }
        (started, completed)
    }
}

impl AppState {
    /// Shared immutable catalog index matching [`AppState::catalog`].
    pub(crate) fn catalog_lookup(&self) -> &CatalogIndex {
        debug_assert!(
            Arc::ptr_eq(&self.catalog, self.catalog_index.catalog_arc()),
            "AppState::catalog was replaced without rebuilding catalog_index"
        );
        &self.catalog_index
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::CatalogIndex;
    use crate::bootstrap::{ServerConfig, bootstrap_with_store, load_catalog_data};
    use crate::hardening::HardeningConfig;
    use persistence::MemoryWorldStore;

    fn test_data_dir() -> std::path::PathBuf {
        std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated")
    }

    #[test]
    fn build_index_matches_catalog_entries() {
        let catalog = Arc::new(load_catalog_data(&test_data_dir()).expect("catalog"));
        let index = CatalogIndex::new(Arc::clone(&catalog));
        assert!(Arc::ptr_eq(index.catalog_arc(), &catalog));
        for sku in &catalog.skus {
            let found = index.sku(&sku.id).expect("indexed sku");
            assert_eq!(found.id, sku.id);
            assert!(index.base(&sku.base_id).is_some());
            assert!(index.category(&sku.category).is_some());
            assert!(index.rarity(&sku.rarity).is_some());
        }
        for base in &catalog.base_items {
            assert_eq!(
                index.base(&base.id).map(|item| item.id.as_str()),
                Some(base.id.as_str())
            );
        }
        assert!(index.sku("not-a-sku").is_none());
        assert!(index.base("not-a-base").is_none());
        assert!(index.collection_name("not-a-collection").is_none());
    }

    #[tokio::test]
    async fn bootstrap_shares_one_catalog_index_arc_across_state_clones() {
        let config = ServerConfig {
            data_dir: test_data_dir(),
            database_url: None,
            operator_key: "test-key".to_string(),
            session_secret: "test-secret".to_string(),
            world_seed: Some(77),
            version: "0.1.0",
            test_helpers: false,
            startup_catchup_max_ticks: None,
            allow_memory_store: true,
            database_connect_attempts: Some(1),
            tick_persist_interval_ms: None,
            hardening: HardeningConfig::permissive_for_tests(),
        };
        let state = bootstrap_with_store(config, Arc::new(MemoryWorldStore::new()))
            .await
            .expect("state");
        let clone = state.clone();
        assert!(std::ptr::eq(state.catalog_lookup(), clone.catalog_lookup()));
        assert!(Arc::ptr_eq(
            &state.catalog,
            state.catalog_index.catalog_arc()
        ));
        let sample = state.catalog.skus.first().expect("sku").id.clone();
        let world_sku = state.catalog_index.sku(&sample).expect("indexed");
        assert_eq!(world_sku.id, sample);
        // Replacing the world (operator reset path) does not change the
        // immutable catalog or its cached index.
        let replacement = state.world.lock().await.clone();
        state
            .replace_world(replacement)
            .await
            .expect("replace world");
        assert!(Arc::ptr_eq(
            &state.catalog,
            state.catalog_index.catalog_arc()
        ));
        assert_eq!(
            state.catalog_index.sku(&sample).map(|sku| sku.id.as_str()),
            Some(sample.as_str())
        );
    }
}
