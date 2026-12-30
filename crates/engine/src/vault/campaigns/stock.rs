//! Featured campaign stock top-up through normal House supply, bounded below
//! soft/hard caps and configured category/house caps.

use domain::rng::StreamRng;

use crate::util::fnv1a;
use crate::vault::floats::draw_unique_float_attributes;
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::vault::unique::sku_is_floatless_unique;
use crate::world::World;

impl World {
    /// Ensures featured stock exists for a campaign SKU via normal House
    /// supply top-ups (bounded below soft cap and category/house caps).
    /// Returns the added units.
    #[allow(clippy::too_many_lines)]
    pub(super) fn ensure_campaign_stock(&mut self, sku: &str, now_ms: i64) -> u64 {
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return 0;
        };
        if !self.is_sku_tradable(sku) || !self.is_sku_promo_eligible(sku) {
            return 0;
        }
        if self.vault_finite_or_scarce_supply(sku) {
            // Finite, scarce/price-capped and limited-container supplies are
            // never restocked by promo campaigns.
            return 0;
        }
        if self.vault_virtual_stock_enabled() {
            // Virtual supply already exposes deterministic baseline stock for
            // every SKU and must not be restocked by promo campaigns; do not
            // materialize per-campaign concrete restock (including scarce
            // SKUs that passed the guard above).
            return 0;
        }
        let current = self.vault_stock_units(sku);
        let configured_target = if meta.stackable {
            self.rules.promos.campaign_restock_stackable_target.max(1)
        } else {
            self.rules.promos.campaign_restock_unique_target.max(1)
        };
        let soft = self.vault_soft_cap_units(sku);
        let hard = self.vault_hard_cap_units(sku);
        let target = configured_target
            .min(soft.saturating_sub(1).max(1))
            .min(hard.saturating_sub(1).max(1))
            .max(1);
        if current >= target {
            return 0;
        }
        let unit_value = self.sku_fvm_cents(sku).max(1);
        let cap_room = self.vault_category_supply_headroom_units(&meta.category, unit_value);
        if cap_room == 0 {
            return 0;
        }
        let mut deficit = (target - current).min(cap_room);
        if deficit == 0 {
            return 0;
        }
        let seed_price = meta.seed_price_cents.max(1);
        let mut rng = StreamRng::derive(
            self.seed,
            "campaign_restock",
            fnv1a(sku.as_bytes()).wrapping_add(
                self.vault
                    .next_campaign_serial
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15),
            ),
        );
        let mut added = 0u64;
        if meta.stackable {
            let qty = deficit;
            let basis = seed_price.saturating_mul(i64::try_from(qty).unwrap_or(i64::MAX));
            if self
                .mint_stack(
                    HOUSE_RETAIL_ACTOR,
                    sku,
                    qty,
                    basis,
                    "campaign_restock",
                    None,
                    None,
                )
                .is_ok()
            {
                self.vault_adjust_stock(sku, i64::try_from(qty).unwrap_or(0));
                added = qty;
            }
        } else {
            let mut seen_attrs: std::collections::BTreeSet<(i64, u32)> = self
                .inventory
                .instances
                .values()
                .filter(|instance| instance.sku == sku)
                .filter_map(|instance| {
                    instance
                        .pattern_seed
                        .map(|seed| (instance.float_micro, seed))
                })
                .collect();
            let floatless = sku_is_floatless_unique(&meta);
            while deficit > 0 {
                let (float_micro, pattern_seed) = if floatless {
                    (0, 0)
                } else {
                    let attrs = draw_unique_float_attributes(
                        &mut rng,
                        meta.min_float_micro,
                        meta.max_float_micro,
                        meta.wear.as_deref(),
                        |float, seed| seen_attrs.contains(&(float, seed)),
                    );
                    seen_attrs.insert(attrs);
                    attrs
                };
                let (float_micro, pattern_seed) = crate::vault::unique::normalize_unique_attributes(
                    &meta,
                    float_micro,
                    pattern_seed,
                );
                let Ok(id) = self.mint_instance(
                    HOUSE_RETAIL_ACTOR,
                    sku,
                    float_micro,
                    meta.wear.clone(),
                    meta.edition.clone(),
                    seed_price,
                    "campaign_restock",
                    None,
                    None,
                ) else {
                    break;
                };
                let (tier, label) = crate::vault::unique::unique_pattern_attributes(
                    &self.catalog,
                    &meta,
                    sku,
                    pattern_seed,
                );
                self.apply_instance_attributes(&id, pattern_seed, tier, label);
                self.vault_adjust_stock(sku, 1);
                added = added.saturating_add(1);
                deficit -= 1;
            }
        }
        if added > 0 {
            let _ = self.refresh_vault_intake_sku(sku, now_ms);
            let _ = self.refresh_vault_category_state(&meta.category);
        }
        added
    }
}
