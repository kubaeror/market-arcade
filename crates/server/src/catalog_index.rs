//! Immutable catalog lookup index shared by public read routes.
//!
//! Built once from the parsed [`Catalog`] stored in [`AppState`]; the catalog
//! and its index are immutable for the process lifetime (an operator world
//! reset replaces only the world, not the catalog). If the server ever swaps
//! `AppState::catalog`, both the catalog and this index must be rebuilt
//! together.

use std::collections::BTreeMap;
use std::sync::Arc;

use domain::catalog::{BaseItem, Catalog, Category, Rarity, Sku};

use crate::state::AppState;

/// Precomputed `BTreeMap` indexes over one immutable [`Catalog`].
pub(crate) struct CatalogIndex {
    catalog: Arc<Catalog>,
    bases: BTreeMap<String, usize>,
    rarities: BTreeMap<String, usize>,
    collections: BTreeMap<String, usize>,
    categories: BTreeMap<String, usize>,
    skus: BTreeMap<String, usize>,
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
        Self {
            catalog,
            bases,
            rarities,
            collections,
            categories,
            skus,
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
