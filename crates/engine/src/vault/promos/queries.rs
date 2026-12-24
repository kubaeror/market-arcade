//! Active promo lookups, views and affected-SKU queries.

use crate::vault::state::Promo;

use super::types::PromoView;

impl crate::world::World {
    /// Returns the active promo for a SKU at the stored world time.
    #[must_use]
    pub fn vault_active_promo(&self, sku: &str) -> Option<Promo> {
        self.vault_active_promo_at(sku, self.world_time_ms)
    }

    /// Returns the active promo for a SKU evaluated at an explicit time.
    #[must_use]
    pub fn vault_active_promo_at(&self, sku: &str, now_ms: i64) -> Option<Promo> {
        if !self.is_sku_promo_eligible(sku) {
            return None;
        }
        self.vault
            .promos
            .iter()
            .filter(|promo| promo.sku == sku && promo.is_active(now_ms))
            .min_by(|a, b| {
                a.start_at_ms
                    .cmp(&b.start_at_ms)
                    .then_with(|| a.id.cmp(&b.id))
            })
            .cloned()
    }

    /// Returns all active promos at the stored world time (sorted by sku/id).
    #[must_use]
    pub fn vault_active_promos(&self) -> Vec<Promo> {
        self.vault_active_promos_at(self.world_time_ms)
    }

    /// Returns all active promos evaluated at an explicit time.
    #[must_use]
    pub fn vault_active_promos_at(&self, now_ms: i64) -> Vec<Promo> {
        let mut promos: Vec<Promo> = self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now_ms) && self.is_sku_promo_eligible(&promo.sku))
            .cloned()
            .collect();
        promos.sort_by(|a, b| a.sku.cmp(&b.sku).then_with(|| a.id.cmp(&b.id)));
        promos
    }

    /// Returns active promo views at the stored world time.
    #[must_use]
    pub fn vault_active_promo_views(&self) -> Vec<PromoView> {
        self.vault_active_promo_views_at(self.world_time_ms)
    }

    /// Returns active promo views evaluated at an explicit time.
    #[must_use]
    pub fn vault_active_promo_views_at(&self, now_ms: i64) -> Vec<PromoView> {
        self.vault_active_promos_at(now_ms)
            .iter()
            .map(|promo| PromoView::at(promo, now_ms))
            .collect()
    }

    /// Returns all promo record views at the stored world time.
    #[must_use]
    pub fn vault_all_promo_views(&self) -> Vec<PromoView> {
        self.vault_all_promo_views_at(self.world_time_ms)
    }

    /// Returns all promo record views evaluated at an explicit time.
    #[must_use]
    pub fn vault_all_promo_views_at(&self, now_ms: i64) -> Vec<PromoView> {
        let mut promos: Vec<Promo> = self
            .vault
            .promos
            .iter()
            .filter(|promo| self.is_sku_promo_eligible(&promo.sku))
            .cloned()
            .collect();
        promos.sort_by(|a, b| {
            b.start_at_ms
                .cmp(&a.start_at_ms)
                .then_with(|| a.id.cmp(&b.id))
        });
        promos
            .iter()
            .map(|promo| PromoView::at(promo, now_ms))
            .collect()
    }

    /// Live SKUs currently affected by an active promo or cooling window.
    #[must_use]
    pub fn promo_affected_skus(&self, now_ms: i64) -> Vec<String> {
        let mut out: Vec<String> = self
            .vault
            .promos
            .iter()
            .filter(|promo| {
                self.is_sku_promo_eligible(&promo.sku)
                    && (promo.is_active(now_ms)
                        || (promo.remaining() == 0
                            && now_ms >= promo.start_at_ms
                            && now_ms < promo.end_at_ms))
            })
            .map(|promo| promo.sku.clone())
            .collect();
        let window = i64::try_from(self.rules.promos.promo_overhang_ms).unwrap_or(0);
        out.extend(
            self.vault
                .promo_overhangs
                .iter()
                .filter(|(sku, overhang)| {
                    self.is_sku_promo_eligible(sku)
                        && now_ms >= overhang.end_at_ms
                        && now_ms < overhang.end_at_ms.saturating_add(window.max(0))
                })
                .map(|(sku, _)| sku.clone()),
        );
        out.sort();
        out.dedup();
        out
    }
}
