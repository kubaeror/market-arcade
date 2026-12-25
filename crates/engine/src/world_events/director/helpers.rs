//! Deterministic target SKU/category sampling and meta popularity helpers.

use std::collections::BTreeSet;

use domain::rng::StreamRng;

use crate::world::World;

impl World {
    pub(super) fn collect_skus(
        &self,
        categories: &[String],
        limit: usize,
        liquidity: Option<&str>,
    ) -> Vec<String> {
        let mut candidates: Vec<(u64, String)> = self
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                self.is_sku_tradable(sku)
                    && (categories.is_empty() || categories.iter().any(|c| c == &meta.category))
            })
            .filter(|(_, meta)| liquidity.is_none_or(|tier| meta.liquidity_tier == tier))
            .map(|(id, meta)| (meta.seed_price_cents.max(1).cast_unsigned(), id.clone()))
            .collect();
        candidates.sort_by(|a, b| a.1.cmp(&b.1));
        candidates
            .into_iter()
            .take(limit)
            .map(|(_, id)| id)
            .collect()
    }

    pub(super) fn pick_skus(
        &self,
        rng: &mut StreamRng,
        categories: &[String],
        count: usize,
        liquidity: Option<&str>,
    ) -> Vec<String> {
        let mut candidates = self.collect_skus(categories, 64, liquidity);
        if candidates.is_empty() {
            candidates = self.collect_skus(&[], 64, liquidity);
        }
        rng.shuffle(&mut candidates);
        candidates.truncate(count);
        candidates
    }

    pub(super) fn pick_categories(&self) -> Vec<String> {
        let mut set = BTreeSet::new();
        for meta in self.catalog.skus.values() {
            set.insert(meta.category.clone());
        }
        set.into_iter().collect()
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
