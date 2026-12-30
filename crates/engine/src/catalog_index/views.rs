use super::state::CatalogIndex;

impl CatalogIndex {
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
}
