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
        let Some(meta) = self.catalog.sku(sku) else {
            return Vec::new();
        };
        let mut keys = vec![Self::meta_category_key(&meta.category)];
        if let Some(collection) = &meta.collection {
            keys.push(Self::meta_collection_key(collection));
        }
        keys.push(Self::meta_family_key(&meta.base_id));
        if let Some(base) = self.catalog.base(&meta.base_id)
            && let Some(weapon) = &base.weapon
        {
            keys.push(Self::meta_weapon_key(weapon));
        }
        keys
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
        let resolved = if key.contains(':') {
            key.to_string()
        } else if self.catalog.skus.values().any(|m| m.category == key) {
            Self::meta_category_key(key)
        } else if self.catalog.bases.contains_key(key) {
            Self::meta_family_key(key)
        } else if self
            .catalog
            .skus
            .values()
            .any(|m| m.collection.as_deref() == Some(key))
        {
            Self::meta_collection_key(key)
        } else {
            key.to_string()
        };
        let current = self.vault_popularity_bps(&resolved);
        let next = current
            .saturating_add(delta_bps)
            .clamp(MIN_POPULARITY_BPS, MAX_POPULARITY_BPS);
        let meta = &mut self.vault.meta;
        if let Some(id) = resolved.strip_prefix("category:") {
            meta.category_bps.insert(id.to_string(), next);
        } else if let Some(id) = resolved.strip_prefix("collection:") {
            meta.collection_bps.insert(id.to_string(), next);
        } else if let Some(id) = resolved.strip_prefix("family:") {
            meta.family_bps.insert(id.to_string(), next);
        } else if let Some(id) = resolved.strip_prefix("weapon:") {
            meta.weapon_bps.insert(id.to_string(), next);
        } else {
            meta.category_bps.insert(resolved, next);
        }
        next
    }
}
