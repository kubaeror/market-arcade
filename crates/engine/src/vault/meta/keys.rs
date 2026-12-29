//! Popularity keys, lazy initialization and keyed popularity lookup/bumps.

use super::state::{MAX_POPULARITY_BPS, MIN_POPULARITY_BPS, NEUTRAL_BPS};

impl crate::world::World {
    /// Popularity key for a category.
    #[must_use]
    pub fn meta_category_key(category: &str) -> String {
        format!("category:{category}")
    }

    /// Popularity key for a collection.
    #[must_use]
    pub fn meta_collection_key(collection: &str) -> String {
        format!("collection:{collection}")
    }

    /// Popularity key for a base skin family.
    #[must_use]
    pub fn meta_family_key(base_id: &str) -> String {
        format!("family:{base_id}")
    }

    /// Popularity key for a weapon family.
    #[must_use]
    pub fn meta_weapon_key(weapon: &str) -> String {
        format!("weapon:{weapon}")
    }

    /// Popularity keys contributing to `demand_score(sku)`.
    #[must_use]
    pub fn vault_meta_keys_for_sku(&self, sku: &str) -> Vec<String> {
        let mut keys = Vec::with_capacity(4);
        self.vault_meta_keys_for_sku_visit(sku, |key| keys.push(key.to_string()));
        keys
    }

    /// Visits popularity keys contributing to `demand_score(sku)` without
    /// allocating an intermediate vector for the common callers.
    pub(crate) fn vault_meta_keys_for_sku_visit(&self, sku: &str, mut visit: impl FnMut(&str)) {
        let Some(meta) = self.catalog.sku(sku) else {
            return;
        };
        let mut buffer = String::with_capacity(32);
        buffer.push_str("category:");
        buffer.push_str(&meta.category);
        visit(&buffer);
        if let Some(collection) = &meta.collection {
            buffer.clear();
            buffer.push_str("collection:");
            buffer.push_str(collection);
            visit(&buffer);
        }
        buffer.clear();
        buffer.push_str("family:");
        buffer.push_str(&meta.base_id);
        visit(&buffer);
        if let Some(base) = self.catalog.base(&meta.base_id)
            && let Some(weapon) = &base.weapon
        {
            buffer.clear();
            buffer.push_str("weapon:");
            buffer.push_str(weapon);
            visit(&buffer);
        }
    }

    /// Initializes the meta popularity maps with neutral values for every
    /// category, collection, family and weapon in the catalog index.
    pub fn ensure_vault_meta_initialized(&mut self) {
        if self.vault.meta.seeded_catalog_skus == self.catalog.skus.len()
            && self.vault.meta.seeded_catalog_bases == self.catalog.bases.len()
        {
            return;
        }
        let meta = &mut self.vault.meta;
        let catalog = &self.catalog;
        for meta_sku in catalog.skus.values() {
            meta.category_bps
                .entry(meta_sku.category.clone())
                .or_insert(NEUTRAL_BPS);
            if let Some(collection) = &meta_sku.collection {
                meta.collection_bps
                    .entry(collection.clone())
                    .or_insert(NEUTRAL_BPS);
            }
            meta.family_bps
                .entry(meta_sku.base_id.clone())
                .or_insert(NEUTRAL_BPS);
        }
        for base in catalog.bases.values() {
            if let Some(weapon) = &base.weapon {
                meta.weapon_bps.entry(weapon.clone()).or_insert(NEUTRAL_BPS);
            }
        }
        meta.seeded_catalog_skus = catalog.skus.len();
        meta.seeded_catalog_bases = catalog.bases.len();
    }

    /// Popularity value in bps for a prefixed key (`category:…`,
    /// `collection:…`, `family:…`, `weapon:…`), or a raw id resolved lazily.
    #[must_use]
    pub fn vault_popularity_bps(&self, key: &str) -> i64 {
        let meta = &self.vault.meta;
        if let Some(id) = key.strip_prefix("category:") {
            return meta.category_bps.get(id).copied().unwrap_or(NEUTRAL_BPS);
        }
        if let Some(id) = key.strip_prefix("collection:") {
            return meta.collection_bps.get(id).copied().unwrap_or(NEUTRAL_BPS);
        }
        if let Some(id) = key.strip_prefix("family:") {
            return meta.family_bps.get(id).copied().unwrap_or(NEUTRAL_BPS);
        }
        if let Some(id) = key.strip_prefix("weapon:") {
            return meta.weapon_bps.get(id).copied().unwrap_or(NEUTRAL_BPS);
        }
        meta.category_bps
            .get(key)
            .or_else(|| meta.collection_bps.get(key))
            .or_else(|| meta.family_bps.get(key))
            .or_else(|| meta.weapon_bps.get(key))
            .copied()
            .unwrap_or(NEUTRAL_BPS)
    }

    /// Event hook: bumps a category/collection/family/weapon popularity key.
    /// Accepts either a bare id (`rifles`, `crate-…`) or a prefixed key.
    pub fn bump_vault_popularity(&mut self, key: &str, delta_bps: i64) -> i64 {
        enum Bucket {
            Category,
            Collection,
            Family,
            Weapon,
        }
        let (bucket, id) = if let Some(id) = key.strip_prefix("category:") {
            (Bucket::Category, id)
        } else if let Some(id) = key.strip_prefix("collection:") {
            (Bucket::Collection, id)
        } else if let Some(id) = key.strip_prefix("family:") {
            (Bucket::Family, id)
        } else if let Some(id) = key.strip_prefix("weapon:") {
            (Bucket::Weapon, id)
        } else if key.contains(':') || self.catalog.category_skus.contains_key(key) {
            (Bucket::Category, key)
        } else if self.catalog.bases.contains_key(key) {
            (Bucket::Family, key)
        } else if self.catalog.collection_skus.contains_key(key) {
            (Bucket::Collection, key)
        } else {
            (Bucket::Category, key)
        };
        let meta = &mut self.vault.meta;
        let map = match bucket {
            Bucket::Category => &mut meta.category_bps,
            Bucket::Collection => &mut meta.collection_bps,
            Bucket::Family => &mut meta.family_bps,
            Bucket::Weapon => &mut meta.weapon_bps,
        };
        let current = map.get(id).copied().unwrap_or(NEUTRAL_BPS);
        let next = current
            .saturating_add(delta_bps)
            .clamp(MIN_POPULARITY_BPS, MAX_POPULARITY_BPS);
        map.insert(id.to_string(), next);
        next
    }
}
