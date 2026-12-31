use super::state::{
    BaseMeta, CatalogIndex, ContainerMeta, SkuMeta, TradableFlagsCache,
    record_catalog_fallback_scan,
};

impl CatalogIndex {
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
