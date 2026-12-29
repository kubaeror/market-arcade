//! Active promo lookups, views and affected-SKU queries.

use std::collections::HashMap;

use domain::enums::TradePlatform;

use crate::vault::state::{HOUSE_RETAIL_ACTOR, Promo};

use super::types::PromoView;

/// Per-call index of the active promo discount for every eligible SKU,
/// matching [`crate::world::World::vault_active_promo_discount_bps_at`]
/// selection (earliest start time, then lowest promo id).
pub(crate) struct ActivePromoDiscountIndex {
    entries: HashMap<String, (i64, String, u64)>,
}

impl ActivePromoDiscountIndex {
    /// Active promo discount in bps for `sku`, if any.
    pub(crate) fn discount_bps(&self, sku: &str) -> Option<u64> {
        self.entries.get(sku).map(|entry| entry.2)
    }
}

impl crate::world::World {
    /// Builds a per-call active-promo discount index over all promo records at
    /// `now_ms`, avoiding a repeated promo-record scan for every SKU in a
    /// multi-SKU sweep. Values are identical to calling
    /// `vault_active_promo_discount_bps_at(sku, now_ms)` per SKU.
    pub(crate) fn active_promo_discount_index_at(&self, now_ms: i64) -> ActivePromoDiscountIndex {
        let mut entries: HashMap<String, (i64, String, u64)> = HashMap::new();
        for promo in &self.vault.promos {
            if !promo.is_active(now_ms) || !self.is_sku_promo_eligible(&promo.sku) {
                continue;
            }
            let replace = match entries.get(&promo.sku) {
                None => true,
                Some((start_at_ms, id, _)) => {
                    promo.start_at_ms < *start_at_ms
                        || (promo.start_at_ms == *start_at_ms && promo.id < *id)
                }
            };
            if replace {
                entries.insert(
                    promo.sku.clone(),
                    (promo.start_at_ms, promo.id.clone(), promo.discount_bps),
                );
            }
        }
        ActivePromoDiscountIndex { entries }
    }

    /// Enforceable purchasable retail stack units for `sku` at `now_ms`:
    /// unlocked, non-collateral concrete house stacks at `now_ms` plus
    /// synthetic virtual baseline capacity only for genuinely unmaterialized
    /// lazy stock, capped by the tracked retail stock. Materialized lazy
    /// baseline stacks are already included in the unlocked house count and
    /// are therefore never double-counted.
    fn vault_purchasable_stack_units_at(&self, sku: &str, now_ms: i64) -> u64 {
        let stock = self.vault_stock_units(sku);
        let unlocked_house = self.available_units_for_at(
            TradePlatform::NonMarket,
            HOUSE_RETAIL_ACTOR,
            sku,
            true,
            now_ms,
        );
        let virtual_remaining = if self.vault_virtual_stock_enabled() {
            stock.saturating_sub(self.vault_total_house_qty(sku))
        } else {
            0
        };
        stock.min(unlocked_house.saturating_add(virtual_remaining))
    }

    /// Effective purchasable retail stock for `sku` at `now_ms`: stackable
    /// SKUs use enforceable unlocked/non-collateral house stock (plus virtual
    /// remaining when enabled); unique SKUs count currently available offer
    /// instances at `now_ms` (unlocked, unescrowed concrete and unsold virtual
    /// offers), never non-purchasable locked/escrowed slots.
    #[must_use]
    pub fn vault_purchasable_stock_units_at(&self, sku: &str, now_ms: i64) -> u64 {
        if !self.is_sku_retail_sellable(sku) {
            return 0;
        }
        let Some(meta) = self.catalog.sku(sku) else {
            return 0;
        };
        if meta.stackable {
            return self.vault_purchasable_stack_units_at(sku, now_ms);
        }
        u64::try_from(self.vault_available_offer_instances_at(sku, now_ms).len())
            .unwrap_or(u64::MAX)
    }

    /// Effective purchasable retail stock for `sku` at the stored world time.
    #[must_use]
    pub fn vault_purchasable_stock_units(&self, sku: &str) -> u64 {
        self.vault_purchasable_stock_units_at(sku, self.world_time_ms)
    }

    /// Effective units purchasable at the active promo price at `now_ms`:
    /// `min(purchasable retail stock at now_ms, promo.remaining)` for an active
    /// eligible promo, `None` when no active eligible promo exists. `Some(0)`
    /// means sold out at the promo price.
    #[must_use]
    pub fn vault_effective_promo_available_units_at(&self, sku: &str, now_ms: i64) -> Option<u64> {
        let promo = self.vault_active_promo_at(sku, now_ms)?;
        Some(
            self.vault_purchasable_stock_units_at(sku, now_ms)
                .min(promo.remaining()),
        )
    }

    /// Effective units purchasable at the active promo price at the stored
    /// world time.
    #[must_use]
    pub fn vault_effective_promo_available_units(&self, sku: &str) -> Option<u64> {
        self.vault_effective_promo_available_units_at(sku, self.world_time_ms)
    }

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

    /// Borrowed discount bps of the active promo for a SKU at `now_ms`.
    #[must_use]
    pub(crate) fn vault_active_promo_discount_bps_at(&self, sku: &str, now_ms: i64) -> Option<u64> {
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
            .map(|promo| promo.discount_bps)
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
            .map(|promo| {
                PromoView::at(
                    promo,
                    now_ms,
                    self.vault_purchasable_stock_units_at(&promo.sku, now_ms),
                )
            })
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
            .map(|promo| {
                let stock = if promo.is_active(now_ms) {
                    self.vault_purchasable_stock_units_at(&promo.sku, now_ms)
                } else {
                    0
                };
                PromoView::at(promo, now_ms, stock)
            })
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

#[cfg(test)]
mod tests {
    use crate::world::initialize_new_world;

    #[test]
    fn active_promo_discount_index_matches_per_sku_query() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let now_ms = 1_700_006_400_000;
        let mut world =
            initialize_new_world(&catalog, &content, &content.config, 730, now_ms).expect("world");
        world.advance_ticks(2);
        let index = world.active_promo_discount_index_at(world.world_time_ms);
        let skus: Vec<String> = world.catalog.skus.keys().cloned().collect();
        assert!(!skus.is_empty());
        for sku in skus {
            assert_eq!(
                index.discount_bps(&sku),
                world.vault_active_promo_discount_bps_at(&sku, world.world_time_ms),
                "promo discount index mismatch for {sku}"
            );
        }
    }
}
