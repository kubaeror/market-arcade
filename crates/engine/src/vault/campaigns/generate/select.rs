use std::collections::BTreeSet;

use domain::rng::StreamRng;

use crate::world::World;
use crate::world_events::content::PromoCampaignTemplate;

use super::super::rotate::{CampaignLeftIndex, campaign_state_with_left};

fn template_is_collection_scoped(template: &PromoCampaignTemplate) -> bool {
    template.kind.contains("collection") || !template.collections.is_empty()
}

/// Collection-scoped templates must resolve to a collection that can supply
/// the minimum featured count. Category-wide templates may fall back to mixed
/// candidates when no single collection reaches that minimum.
pub(super) fn missing_required_valid_collection(
    template: &PromoCampaignTemplate,
    has_candidate_collections: bool,
    valid_collections_empty: bool,
) -> bool {
    template_is_collection_scoped(template) && has_candidate_collections && valid_collections_empty
}

impl World {
    pub(in crate::vault::campaigns) fn vault_promo_templates(&self) -> Vec<PromoCampaignTemplate> {
        self.world_events.content.promo_campaigns.clone()
    }

    pub(in crate::vault::campaigns) fn active_campaign_kinds(
        &self,
        now_ms: i64,
        index: &CampaignLeftIndex,
    ) -> BTreeSet<String> {
        self.vault
            .promo_campaigns
            .iter()
            .filter(|campaign| {
                campaign_state_with_left(campaign, now_ms, index.left(&campaign.id)) == "active"
            })
            .map(|campaign| campaign.kind.clone())
            .collect()
    }

    /// Picks a weighted template excluding campaign kinds already active
    /// (or upcoming when requested).
    pub(in crate::vault::campaigns) fn pick_campaign_template(
        rng: &mut StreamRng,
        templates: &[PromoCampaignTemplate],
        excluded_kinds: &BTreeSet<String>,
    ) -> Option<PromoCampaignTemplate> {
        let candidates: Vec<&PromoCampaignTemplate> = templates
            .iter()
            .filter(|template| template.weight_bps > 0)
            .filter(|template| !excluded_kinds.contains(&template.kind))
            .collect();
        if candidates.is_empty() {
            return None;
        }
        let total: i64 = candidates
            .iter()
            .map(|template| i64::try_from(template.weight_bps).unwrap_or(i64::MAX))
            .fold(0i64, i64::saturating_add)
            .max(1);
        let mut roll = rng.range_i64(0, total);
        for template in &candidates {
            roll -= i64::try_from(template.weight_bps)
                .unwrap_or(i64::MAX)
                .max(1);
            if roll < 0 {
                return Some((*template).clone());
            }
        }
        candidates.last().map(|template| (*template).clone())
    }

    pub(super) fn resolve_campaign_collection(
        template: &PromoCampaignTemplate,
        rng: &mut StreamRng,
        collections: &BTreeSet<&str>,
    ) -> Option<String> {
        if !template.kind.contains("collection")
            && !template.collections.is_empty()
            && template.collections.len() == 1
        {
            return template.collections.first().cloned();
        }
        if template.collections.len() > 1 {
            let mut allowed = template.collections.clone();
            allowed.sort();
            rng.shuffle(&mut allowed);
            return allowed.first().cloned();
        }
        if template.kind.contains("collection") || template.collections.is_empty() {
            if collections.is_empty() {
                return None;
            }
            let mut collections: Vec<&str> = collections.iter().copied().collect();
            rng.shuffle(&mut collections);
            return collections
                .first()
                .map(|collection| (*collection).to_string());
        }
        None
    }

    #[cfg(test)]
    pub(super) fn template_candidates(
        &self,
        template: &PromoCampaignTemplate,
        collection: Option<&str>,
        excluded_skus: &BTreeSet<String>,
        now_ms: i64,
    ) -> Vec<String> {
        if self.vault_virtual_stock_enabled() {
            let baseline = crate::vault::intake::caps::cached_vault_virtual_baseline(
                &self.catalog,
                &self.market,
                &self.rules,
                self.seed,
            );
            self.template_candidates_virtual(template, collection, excluded_skus, now_ms, &baseline)
                .0
                .into_iter()
                .map(str::to_string)
                .collect()
        } else {
            self.template_candidates_with_collections_catalog(
                template,
                collection,
                excluded_skus,
                now_ms,
            )
            .0
            .into_iter()
            .map(str::to_string)
            .collect()
        }
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn template_candidates_virtual<'b>(
        &self,
        template: &PromoCampaignTemplate,
        collection: Option<&str>,
        excluded_skus: &BTreeSet<String>,
        now_ms: i64,
        baseline: &'b crate::vault::intake::caps::VaultVirtualBaseline,
    ) -> (Vec<&'b str>, BTreeSet<&'b str>) {
        use crate::vault::state::IntakeState;
        use crate::vault::virtual_stock::intake_state_for_target;

        let collect_collections = collection.is_none()
            && (template.kind.contains("collection") || template.collections.is_empty())
            && template.collections.len() <= 1;
        let mut active_promo_skus: Vec<&str> = self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now_ms))
            .map(|promo| promo.sku.as_str())
            .collect();
        active_promo_skus.sort_unstable();
        active_promo_skus.dedup();
        let has_price_filter =
            template.max_price_cents.is_some() || template.min_price_cents.is_some();
        let price_context = has_price_filter
            .then(|| crate::valuation::dynamics::DerivedBaselineContext::for_world(self));
        let min_sale_cents = self.rules.vault.pricing.min_sale_cents.max(1);
        let drift_bound_bps = if has_price_filter {
            i64::try_from(self.rules.simulation.volatility.daily_drift_max_bps)
                .unwrap_or(1_200)
                .clamp(1, 10_000)
                .saturating_mul(2)
        } else {
            0
        };
        let event_shocks = has_price_filter.then(|| self.campaign_event_shock_map());
        let mut excluded_iter = excluded_skus.iter().peekable();
        let mut active_iter = active_promo_skus.iter().peekable();
        let mut vault_iter = self.vault.skus.iter().peekable();
        let mut stock_iter = self.vault.stock_units.iter().peekable();
        let mut market_iter = has_price_filter.then(|| self.market.skus.keys().peekable());
        let mut out = Vec::new();
        let mut collections = BTreeSet::new();
        for entry in baseline.entries() {
            if !entry.tradable {
                continue;
            }
            if !template.categories.is_empty()
                && !template.categories.iter().any(|c| c == &entry.category)
            {
                continue;
            }
            if let Some(collection) = collection {
                if entry.collection.as_deref() != Some(collection) {
                    continue;
                }
            } else if !template.collections.is_empty()
                && !entry
                    .collection
                    .as_ref()
                    .is_some_and(|c| template.collections.contains(c))
            {
                continue;
            }
            let sku = entry.sku.as_str();
            while excluded_iter.peek().is_some_and(|key| key.as_str() < sku) {
                excluded_iter.next();
            }
            if excluded_iter.peek().is_some_and(|key| key.as_str() == sku) {
                continue;
            }
            while active_iter.peek().is_some_and(|key| **key < sku) {
                active_iter.next();
            }
            if active_iter.peek().is_some_and(|key| **key == sku) {
                continue;
            }
            while vault_iter.peek().is_some_and(|(key, _)| key.as_str() < sku) {
                vault_iter.next();
            }
            let vault_state = vault_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku)
                .map(|(_, state)| state.intake_state);
            while stock_iter.peek().is_some_and(|(key, _)| key.as_str() < sku) {
                stock_iter.next();
            }
            let stock_override = stock_iter
                .peek()
                .filter(|(key, _)| key.as_str() == sku)
                .map(|(_, qty)| **qty);
            let state = if let Some(state) = vault_state {
                state
            } else if let Some(stock) = stock_override {
                intake_state_for_target(&self.rules.vault, entry.target_units_micro, stock)
            } else {
                entry.state
            };
            let current_stock = stock_override.unwrap_or(entry.base_stock);
            if state == IntakeState::Full
                || current_stock == 0
                || crate::vault::supply::is_finite_or_scarce_supply(
                    entry.supply_tier,
                    entry.base_stock,
                )
            {
                continue;
            }
            if has_price_filter {
                if !entry.has_seed {
                    continue;
                }
                let untouched_vault = vault_state.is_none() && stock_override.is_none();
                let market_touched = if let Some(iter) = market_iter.as_mut() {
                    while iter.peek().is_some_and(|key| key.as_str() < sku) {
                        iter.next();
                    }
                    iter.peek().is_some_and(|key| key.as_str() == sku)
                } else {
                    false
                };
                let price_ok = if untouched_vault && !market_touched {
                    let event_shock = event_shocks
                        .as_ref()
                        .and_then(|shocks| shocks.get(sku).copied())
                        .unwrap_or(0);
                    let offset_bound_bps =
                        drift_bound_bps.saturating_add(event_shock.saturating_abs());
                    let low_ref = crate::valuation::scale_bps(
                        entry.anchor_cents,
                        10_000i64.saturating_sub(offset_bound_bps).max(0),
                    )
                    .saturating_sub(1)
                    .clamp(entry.collar_min_cents, entry.collar_max_cents)
                    .max(1);
                    let high_ref = crate::valuation::scale_bps(
                        entry.anchor_cents,
                        10_000i64.saturating_add(offset_bound_bps),
                    )
                    .saturating_add(1)
                    .clamp(entry.collar_min_cents, entry.collar_max_cents)
                    .max(low_ref);
                    let sale_bps = entry.untouched_sale_bps.max(1);
                    let container_floor = self.container_sale_floor_cents(sku).unwrap_or(0);
                    let sale_low = crate::vault::pricing::round_bps(low_ref, sale_bps)
                        .max(min_sale_cents)
                        .max(container_floor);
                    let sale_high = crate::vault::pricing::round_bps(high_ref, sale_bps)
                        .max(min_sale_cents)
                        .max(container_floor);
                    if template.max_price_cents.is_some_and(|max| sale_low > max)
                        || template.min_price_cents.is_some_and(|min| sale_high < min)
                    {
                        false
                    } else if template.min_price_cents.is_none_or(|min| sale_low >= min)
                        && template.max_price_cents.is_none_or(|max| sale_high <= max)
                    {
                        true
                    } else {
                        let context = price_context
                            .as_ref()
                            .expect("price context built when price filter active");
                        let reference = self
                            .campaign_untouched_fvm_with_shock(
                                context,
                                sku,
                                entry.seed_price_cents,
                                &entry.seed_liquidity_tier,
                                entry.supply_tier,
                                event_shock,
                            )
                            .max(1);
                        let sale = crate::vault::pricing::round_bps(reference, sale_bps)
                            .max(min_sale_cents)
                            .max(container_floor);
                        template.max_price_cents.is_none_or(|max| sale <= max)
                            && template.min_price_cents.is_none_or(|min| sale >= min)
                    }
                } else {
                    let Ok(derived) = self.derived_market_state(sku) else {
                        continue;
                    };
                    let sale = if untouched_vault {
                        crate::vault::pricing::round_bps(
                            derived.reference_cents.max(1),
                            entry.untouched_sale_bps.max(1),
                        )
                        .max(min_sale_cents)
                        .max(self.container_sale_floor_cents(sku).unwrap_or(0))
                    } else {
                        let Ok(sale) = crate::vault::pricing::sku_normal_sale_from_reference(
                            self,
                            sku,
                            None,
                            derived.reference_cents,
                        ) else {
                            continue;
                        };
                        sale
                    };
                    template.max_price_cents.is_none_or(|max| sale <= max)
                        && template.min_price_cents.is_none_or(|min| sale >= min)
                };
                if !price_ok {
                    continue;
                }
            }
            if collect_collections && let Some(collection) = entry.collection.as_deref() {
                collections.insert(collection);
            }
            out.push(sku);
        }
        (out, collections)
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn template_candidates_with_collections_catalog<'a>(
        &'a self,
        template: &PromoCampaignTemplate,
        collection: Option<&str>,
        excluded_skus: &BTreeSet<String>,
        now_ms: i64,
    ) -> (Vec<&'a str>, BTreeSet<&'a str>) {
        let collect_collections = collection.is_none()
            && (template.kind.contains("collection") || template.collections.is_empty())
            && template.collections.len() <= 1;
        let active_promo_skus: std::collections::HashSet<&str> = self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now_ms))
            .map(|promo| promo.sku.as_str())
            .collect();
        let catalog = &self.catalog;
        let has_price_filter =
            template.max_price_cents.is_some() || template.min_price_cents.is_some();
        let eligible = |sku: &str| -> bool {
            !excluded_skus.contains(sku)
                && !active_promo_skus.contains(sku)
                && !self.vault_finite_or_scarce_supply(sku)
                && self.vault_stock_units(sku) > 0
                && self.vault_effective_intake_state_with_baseline(sku, None)
                    != crate::vault::state::IntakeState::Full
        };
        let price_ok = |sku: &str| -> bool {
            let Ok(derived) = self.derived_market_state(sku) else {
                return false;
            };
            let Ok(sale) = crate::vault::pricing::sku_normal_sale_from_reference(
                self,
                sku,
                None,
                derived.reference_cents,
            ) else {
                return false;
            };
            template.max_price_cents.is_none_or(|max| sale <= max)
                && template.min_price_cents.is_none_or(|min| sale >= min)
        };
        let matches = |sku: &str, meta: &crate::catalog_index::SkuMeta| -> bool {
            if !catalog.sku_meta_is_tradable(meta) {
                return false;
            }
            if !template.categories.is_empty()
                && !template.categories.iter().any(|c| c == &meta.category)
            {
                return false;
            }
            if let Some(collection) = collection {
                if meta.collection.as_deref() != Some(collection) {
                    return false;
                }
            } else if !template.collections.is_empty()
                && !meta
                    .collection
                    .as_ref()
                    .is_some_and(|c| template.collections.contains(c))
            {
                return false;
            }
            eligible(sku) && (!has_price_filter || price_ok(sku))
        };
        let mut out = Vec::new();
        let mut collections = BTreeSet::new();
        if let Some(collection) = collection {
            if let Some(skus) = catalog.collection_skus.get(collection) {
                for sku in skus {
                    if let Some(meta) = catalog.sku(sku)
                        && matches(sku, meta)
                    {
                        out.push(sku.as_str());
                    }
                }
            }
        } else if !template.categories.is_empty() || !template.collections.is_empty() {
            let mut skus: Vec<&str> = Vec::new();
            if template.categories.is_empty() {
                for collection in &template.collections {
                    if let Some(list) = catalog.collection_skus.get(collection) {
                        skus.extend(list.iter().map(String::as_str));
                    }
                }
            } else {
                for category in &template.categories {
                    if let Some(list) = catalog.category_skus.get(category) {
                        skus.extend(list.iter().map(String::as_str));
                    }
                }
            }
            skus.sort_unstable();
            skus.dedup();
            for sku in skus {
                if let Some(meta) = catalog.sku(sku)
                    && matches(sku, meta)
                {
                    if collect_collections && let Some(collection) = meta.collection.as_deref() {
                        collections.insert(collection);
                    }
                    out.push(sku);
                }
            }
        } else {
            for (index, sku) in catalog.tradable_skus.iter().enumerate() {
                let sku = sku.as_str();
                if eligible(sku) && (!has_price_filter || price_ok(sku)) {
                    if collect_collections
                        && let Some(collection) = catalog
                            .tradable_sku_collections
                            .get(index)
                            .and_then(|collection| collection.as_deref())
                    {
                        collections.insert(collection);
                    }
                    out.push(sku);
                }
            }
        }
        (out, collections)
    }
}
