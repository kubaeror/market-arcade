//! Deterministic target SKU/category sampling and meta popularity helpers.

use domain::rng::StreamRng;

use crate::world::World;

impl World {
    /// Collects every tradable SKU matching the category/liquidity filters in
    /// canonical sorted order (no lexicographic prefix truncation).
    pub(super) fn collect_skus(
        &self,
        categories: &[String],
        liquidity: Option<&str>,
    ) -> Vec<String> {
        self.catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                self.is_sku_tradable(sku)
                    && (categories.is_empty() || categories.iter().any(|c| c == &meta.category))
            })
            .filter(|(_, meta)| liquidity.is_none_or(|tier| meta.liquidity_tier == tier))
            .map(|(id, _)| id.clone())
            .collect()
    }

    /// Deterministically samples up to `count` distinct SKUs from the full
    /// filtered category pool.
    pub(super) fn pick_skus(
        &self,
        rng: &mut StreamRng,
        categories: &[String],
        count: usize,
        liquidity: Option<&str>,
    ) -> Vec<String> {
        let mut candidates = self.collect_skus(categories, liquidity);
        if candidates.is_empty() && !categories.is_empty() {
            candidates = self.collect_skus(&[], liquidity);
        }
        rng.shuffle(&mut candidates);
        candidates.truncate(count);
        candidates
    }

    pub(super) fn pick_categories(&self) -> Vec<String> {
        self.catalog.category_skus.keys().cloned().collect()
    }

    pub(super) fn bump_meta_for_targets(
        &mut self,
        targets: &[String],
        categories: &[String],
        delta_bps: i64,
    ) {
        if delta_bps == 0 {
            return;
        }
        for category in categories {
            self.bump_vault_popularity(category, delta_bps);
        }
        for sku in targets {
            let keys = self.vault_meta_keys_for_sku(sku);
            for key in keys.into_iter().skip(1) {
                self.bump_vault_popularity(&key, delta_bps);
            }
        }
    }
}
