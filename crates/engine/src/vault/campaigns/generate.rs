//! Deterministic hero campaign creation: template selection, SKU/collection
//! choice, discount/duration rolls, promo slot cap enforcement and records.

use std::collections::BTreeSet;

use domain::rng::StreamRng;

use crate::mib::MibSignal;
use crate::util::{range_bounds, roll_range};
use crate::vault::promos::MAX_PROMO_RECORDS;
use crate::vault::state::{Promo, PromoCampaign};
use crate::world::World;
use crate::world_events::content::PromoCampaignTemplate;

use super::MAX_CAMPAIGN_RECORDS;
use super::rotate::{CampaignLeftIndex, campaign_state_with_left};

fn template_is_collection_scoped(template: &PromoCampaignTemplate) -> bool {
    template.kind.contains("collection") || !template.collections.is_empty()
}

/// Collection-scoped templates must resolve to a collection that can supply
/// the minimum featured count. Category-wide templates may fall back to mixed
/// candidates when no single collection reaches that minimum.
fn missing_required_valid_collection(
    template: &PromoCampaignTemplate,
    has_candidate_collections: bool,
    valid_collections_empty: bool,
) -> bool {
    template_is_collection_scoped(template) && has_candidate_collections && valid_collections_empty
}

impl World {
    pub(super) fn vault_promo_templates(&self) -> Vec<PromoCampaignTemplate> {
        self.world_events.content.promo_campaigns.clone()
    }

    pub(super) fn active_campaign_kinds(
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
    pub(super) fn pick_campaign_template(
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

    fn resolve_campaign_collection(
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
    fn template_candidates_virtual<'b>(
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
    fn template_candidates_with_collections_catalog<'a>(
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

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(super) fn create_campaign_from_template(
        &mut self,
        template: &PromoCampaignTemplate,
        start_at_ms: i64,
        now_ms: i64,
        excluded_skus: &BTreeSet<String>,
        max_promos: usize,
        index: &mut CampaignLeftIndex,
    ) -> Option<String> {
        let promos_cfg = self.rules.promos.clone();
        let max_concurrent = usize::from(promos_cfg.max_concurrent.max(1));
        let live_promos = self.vault_live_promo_count(now_ms);
        let available_slots = max_concurrent.saturating_sub(live_promos).min(max_promos);
        if available_slots == 0 {
            return None;
        }
        let (feat_lo, feat_hi) = range_bounds(&template.featured_skus_range, (4, 5));
        let (cfg_lo, cfg_hi) = range_bounds(&promos_cfg.featured_skus_range, (4, 5));
        let lo = feat_lo.max(cfg_lo).max(1);
        let hi = feat_hi.min(cfg_hi).max(lo);
        // Never truncate a campaign below the configured/template featured
        // minimum just to squeeze into a tight promo cap.
        let lo_usize = usize::try_from(lo).unwrap_or(1).max(1);
        if available_slots < lo_usize {
            return None;
        }
        let serial = self.vault.next_campaign_serial;
        let campaign_id = format!("camp_{serial:08}");
        let mut rng = StreamRng::derive(self.seed, "vault_campaign_template", serial);
        let baseline_arc = self.vault_virtual_stock_enabled().then(|| {
            crate::vault::intake::caps::cached_vault_virtual_baseline(
                &self.catalog,
                &self.market,
                &self.rules,
                self.seed,
            )
        });
        let baseline = baseline_arc.as_deref();
        let (mut probe, collection) = if let Some(baseline) = baseline {
            let (mut probe, collections) =
                self.template_candidates_virtual(template, None, excluded_skus, now_ms, baseline);
            let has_candidate_collections = !collections.is_empty();
            let valid_collections: BTreeSet<&str> = collections
                .into_iter()
                .filter(|collection| {
                    probe
                        .iter()
                        .filter(|sku| {
                            baseline
                                .sku_baseline(sku)
                                .and_then(|entry| entry.collection.as_deref())
                                == Some(*collection)
                        })
                        .count()
                        >= lo_usize
                })
                .collect();
            if missing_required_valid_collection(
                template,
                has_candidate_collections,
                valid_collections.is_empty(),
            ) {
                return None;
            }
            let collection =
                Self::resolve_campaign_collection(template, &mut rng, &valid_collections);
            if let Some(collection) = collection.as_deref() {
                probe.retain(|sku| {
                    baseline
                        .sku_baseline(sku)
                        .and_then(|entry| entry.collection.as_deref())
                        == Some(collection)
                });
            }
            (probe, collection)
        } else {
            let (probe, collections) = self.template_candidates_with_collections_catalog(
                template,
                None,
                excluded_skus,
                now_ms,
            );
            let has_candidate_collections = !collections.is_empty();
            let valid_collections: BTreeSet<&str> = collections
                .into_iter()
                .filter(|collection| {
                    probe
                        .iter()
                        .filter(|sku| {
                            self.catalog
                                .sku(sku)
                                .and_then(|meta| meta.collection.as_deref())
                                == Some(*collection)
                        })
                        .count()
                        >= lo_usize
                })
                .collect();
            if missing_required_valid_collection(
                template,
                has_candidate_collections,
                valid_collections.is_empty(),
            ) {
                return None;
            }
            let collection =
                Self::resolve_campaign_collection(template, &mut rng, &valid_collections);
            let probe = if let Some(collection) = collection.as_deref() {
                self.template_candidates_with_collections_catalog(
                    template,
                    Some(collection),
                    excluded_skus,
                    now_ms,
                )
                .0
            } else {
                probe
            };
            (probe, collection)
        };
        if probe.is_empty() {
            return None;
        }
        let rolled = usize::try_from(roll_range(&mut rng, lo, hi))
            .unwrap_or(4)
            .max(1);
        if probe.len() < lo_usize {
            return None;
        }
        let wanted = rolled.min(available_slots).min(probe.len()).max(1);
        if wanted < lo_usize {
            return None;
        }
        let mut sku_rng = StreamRng::derive(
            self.seed,
            "vault_campaign_skus",
            serial.wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        sku_rng.shuffle(&mut probe);
        let featured: Vec<String> = probe.into_iter().take(wanted).map(str::to_string).collect();
        if featured.is_empty() {
            return None;
        }
        let (t_lo, t_hi) = range_bounds(&template.duration_range_ms, (21_600_000, 129_600_000));
        let (c_lo, c_hi) = range_bounds(
            &promos_cfg.campaign_duration_range_ms,
            (21_600_000, 129_600_000),
        );
        let dur_lo = t_lo.max(c_lo);
        let dur_hi = t_hi.min(c_hi).max(dur_lo);
        let duration_ms = i64::try_from(roll_range(&mut rng, dur_lo, dur_hi)).unwrap_or(43_200_000);
        let end_at_ms = start_at_ms.saturating_add(duration_ms.max(1));
        let (disc_lo, disc_hi) = range_bounds(&template.discount_range_bps, (2_000, 5_000));
        let disc_lo = disc_lo
            .max(promos_cfg.min_discount_bps)
            .min(promos_cfg.max_discount_bps);
        let disc_hi = disc_hi
            .max(disc_lo)
            .min(promos_cfg.max_discount_bps.max(disc_lo));
        let stock_range = &promos_cfg.stock_limit_range;
        let max_qty = stock_range.get(1).copied().unwrap_or(250).max(1);
        let standard_multiplier = self
            .rules
            .difficulties
            .get("standard")
            .map_or(1_000_000, |anchors| {
                anchors.promo_stock_multiplier_micro.max(100_000)
            });
        let active_now = start_at_ms <= now_ms;
        let signal_sku = collection.as_deref().map(Self::meta_collection_key);
        // Pre-validate featured candidates and container discount ceilings
        // before any campaign-restock mutation or RNG draws so a skipped
        // campaign (below featured minimum) leaves stock/inventory/ledger
        // untouched and never advances campaign/promo serials.
        let mut prepared: Vec<(String, Option<u64>)> = Vec::new();
        let mut needs_stock_backup = false;
        for sku in &featured {
            if self.vault_finite_or_scarce_supply(sku) {
                continue;
            }
            let container_max_discount = if self.catalog.container_by_sku(sku).is_some() {
                let max_discount = self.container_promo_max_discount_bps(sku);
                if max_discount == 0 {
                    continue;
                }
                Some(max_discount)
            } else {
                None
            };
            if self.vault_purchasable_stock_units(sku) == 0 {
                if self.campaign_stock_topup_plan(sku).is_none() {
                    continue;
                }
                needs_stock_backup = true;
            }
            prepared.push((sku.clone(), container_max_discount));
        }
        if prepared.len() < lo_usize {
            return None;
        }
        let backup = needs_stock_backup.then(|| self.clone());
        let mut promos = Vec::new();
        let mut featured_skus = Vec::new();
        let mut next_promo_serial = self.vault.next_promo_serial;
        for (sku, container_max_discount) in prepared {
            let _ = self.ensure_campaign_stock(&sku, now_ms);
            if self.vault_finite_or_scarce_supply(&sku) {
                continue;
            }
            let stock = self.vault_purchasable_stock_units(&sku);
            if stock == 0 {
                continue;
            }
            let discount = if let Some(max_discount) = container_max_discount {
                roll_range(&mut rng, disc_lo, disc_hi)
                    .min(9_000)
                    .min(max_discount)
            } else {
                roll_range(&mut rng, disc_lo, disc_hi).min(9_000)
            };
            let base_qty = stock.min(max_qty).max(1);
            let qty_limit = u64::try_from(crate::valuation::mul_div_sat(
                i64::try_from(base_qty).unwrap_or(1),
                standard_multiplier,
                1_000_000,
            ))
            .unwrap_or(base_qty)
            .clamp(1, max_qty);
            let promo_serial = next_promo_serial;
            let promo_id = format!("promo_{promo_serial:08}");
            next_promo_serial = promo_serial.saturating_add(1);
            promos.push(Promo {
                id: promo_id,
                kind: template.kind.clone(),
                sku: sku.clone(),
                discount_bps: discount,
                qty_limit,
                qty_sold: 0,
                start_at_ms,
                end_at_ms,
                created_at_ms: now_ms,
                campaign_id: Some(campaign_id.clone()),
                campaign_kind: Some(template.kind.clone()),
            });
            featured_skus.push(sku);
        }
        if featured_skus.len() < lo_usize {
            if let Some(backup) = backup {
                *self = backup;
            }
            return None;
        }
        self.vault.next_promo_serial = next_promo_serial;
        if active_now {
            for sku in &featured_skus {
                self.vault_ensure_sku_state(sku).last_promo_at_ms = Some(now_ms);
            }
        }
        let campaign = PromoCampaign {
            id: campaign_id.clone(),
            template_id: template.id.clone(),
            kind: template.kind.clone(),
            title: template.title.clone(),
            subtitle: template.subtitle.clone(),
            eyebrow: template.eyebrow.clone(),
            badge: template.badge.clone(),
            cta_label: template.cta_label.clone(),
            theme: template.theme.clone(),
            accent: template.accent.clone(),
            gradient: template.gradient.clone(),
            banner_art: template.banner_art.clone(),
            categories: template.categories.clone(),
            collections: template.collections.clone(),
            collection,
            min_price_cents: template.min_price_cents,
            max_price_cents: template.max_price_cents,
            sort: template.sort.clone(),
            discount_min_bps: disc_lo,
            discount_max_bps: disc_hi,
            starts_at_ms: start_at_ms,
            ends_at_ms: end_at_ms,
            created_at_ms: now_ms,
            featured_skus,
            boom_kinds: template.boom_kinds.clone(),
            ended_early_ms: None,
        };
        self.vault.next_campaign_serial = serial.saturating_add(1);
        let campaign_title = campaign.title.clone();
        let campaign_subtitle = campaign.subtitle.clone();
        self.vault.promo_campaigns.push(campaign);
        if active_now && !self.seed_only {
            let _ = self.notify_all_profiles_once(
                crate::world_events::StartNotifyScope::Campaign,
                "promo_started",
                &campaign_id,
                &format!("Promo live: {campaign_title}"),
                &campaign_subtitle,
                now_ms,
            );
        }
        let mut promo_caps: std::collections::BTreeMap<String, i64> =
            std::collections::BTreeMap::new();
        let mut active_promo_skus: Vec<String> = Vec::new();
        for promo in promos {
            let active = promo.is_active(now_ms);
            let sku = promo.sku.clone();
            if active {
                active_promo_skus.push(sku.clone());
                self.emit_mib(MibSignal::DemandSignal {
                    sku: Some(signal_sku.clone().unwrap_or_else(|| promo.sku.clone())),
                    qty: 0,
                    gross_cents: 0,
                    side: None,
                    source: format!("vault_campaign_{}", promo.kind),
                    strength_bps: i64::try_from(promo.discount_bps / 5)
                        .unwrap_or(0)
                        .min(2_000),
                });
                self.emit_mib(MibSignal::AttentionSignal {
                    sku: if signal_sku.is_some() {
                        None
                    } else {
                        Some(promo.sku.clone())
                    },
                    score_bps: 5_000,
                    reason: "vault_campaign".to_string(),
                    related_id: Some(promo.id.clone()),
                });
            }
            self.record_promo_overhang(&promo);
            self.vault.promos.push(promo);
            if active
                && !self.seed_only
                && let Ok(quote) = crate::vault::pricing::sku_quote(self, &sku, None)
            {
                let limit = quote.sale_cents.max(1);
                promo_caps
                    .entry(sku.clone())
                    .and_modify(|cap| *cap = (*cap).min(limit))
                    .or_insert(limit);
            }
        }
        if !promo_caps.is_empty() {
            self.cancel_bot_wanted_ads_above_caps(&promo_caps, now_ms);
            self.cancel_bot_buy_orders_above_caps(&promo_caps, now_ms);
        }
        for sku in active_promo_skus {
            self.market_maker_on_promo_change(&sku, now_ms);
        }
        if self.vault.promos.len() > MAX_PROMO_RECORDS {
            let overflow = self.vault.promos.len() - MAX_PROMO_RECORDS;
            self.vault.promos.drain(0..overflow);
        }
        index.rebuild(self);
        self.prune_campaign_records(index);
        Some(campaign_id)
    }

    pub(super) fn prune_campaign_records(&mut self, index: &mut CampaignLeftIndex) {
        let now = self.world_time_ms;
        let mut removed_any = false;
        while self.vault.promo_campaigns.len() > MAX_CAMPAIGN_RECORDS {
            let oldest_ended = self
                .vault
                .promo_campaigns
                .iter()
                .enumerate()
                .filter(|(_, campaign)| {
                    campaign_state_with_left(campaign, now, index.left(&campaign.id)) == "ended"
                })
                .min_by_key(|(_, campaign)| (campaign.ends_at_ms, campaign.id.clone()))
                .map(|(index, _)| index);
            let remove_index = oldest_ended.unwrap_or(0);
            let removed = self.vault.promo_campaigns.remove(remove_index);
            self.vault
                .promos
                .retain(|promo| promo.campaign_id.as_deref() != Some(removed.id.as_str()));
            index.remove_campaign(&removed.id);
            removed_any = true;
        }
        if removed_any {
            index.rebuild(self);
        }
        // Bound the start-notification idempotency set to retained campaigns.
        let retained: BTreeSet<String> = self
            .vault
            .promo_campaigns
            .iter()
            .map(|campaign| campaign.id.clone())
            .collect();
        self.world_events
            .campaign_start_notified
            .retain(|id| retained.contains(id));
    }

    /// Ends a campaign early (used only to make room for a boom tie-in or the
    /// hard hero/global promo caps) and shortens its live promo windows.
    pub(super) fn end_campaign_early(&mut self, campaign_id: &str, now_ms: i64) {
        if let Some(campaign) = self
            .vault
            .promo_campaigns
            .iter_mut()
            .find(|campaign| campaign.id == campaign_id)
            && campaign.ended_early_ms.is_none()
        {
            campaign.ended_early_ms = Some(now_ms);
        }
        let mut updated = Vec::new();
        for promo in &mut self.vault.promos {
            if promo.campaign_id.as_deref() == Some(campaign_id) {
                promo.end_at_ms = promo.end_at_ms.min(now_ms);
                updated.push(promo.clone());
            }
        }
        for promo in updated {
            self.record_promo_overhang(&promo);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet, VecDeque};

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};

    use super::PromoCampaignTemplate;
    use crate::vault::IntakeState;
    use crate::vault::supply::SupplyTier;
    use crate::vault::virtual_stock::VIRTUAL_STOCK_SKU_THRESHOLD;
    use crate::world::initialize_new_world;

    fn load_virtual_world() -> crate::world::World {
        load_virtual_world_with_container_seed(None)
    }

    fn load_virtual_world_with_container_seed(container_seed: Option<i64>) -> crate::world::World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text = std::fs::read_to_string(data_dir.join("catalog.json"))
            .expect("read repository catalog");
        let mut catalog = parse_catalog(&catalog_text).expect("catalog parses");
        if let Some(seed_price) = container_seed {
            let container_skus: BTreeSet<String> = catalog
                .containers
                .iter()
                .map(|container| container.sku.clone())
                .collect();
            for sku in &mut catalog.skus {
                if container_skus.contains(&sku.id) {
                    sku.seed_price_cents = seed_price;
                }
            }
        }
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let content = parse_content(&documents).expect("content parses");
        let template = catalog
            .skus
            .iter()
            .find(|sku| sku.stackable)
            .cloned()
            .expect("stackable template");
        let mut index = 0usize;
        while catalog.skus.len() < VIRTUAL_STOCK_SKU_THRESHOLD + 3 {
            let mut sku = template.clone();
            sku.id = format!("{}_virt_template_{index}", sku.id);
            catalog.skus.push(sku);
            index += 1;
        }
        initialize_new_world(&catalog, &content, &content.config, 730, 1_700_006_400_000)
            .expect("virtual world initializes")
    }

    #[test]
    fn template_candidates_excludes_non_tradable_keys_and_collectibles() {
        let world = load_virtual_world();
        let key_template = PromoCampaignTemplate {
            categories: vec!["keys".to_string()],
            ..PromoCampaignTemplate::default()
        };
        assert!(
            world
                .template_candidates(&key_template, None, &BTreeSet::new(), world.world_time_ms)
                .is_empty(),
            "keys are never eligible for campaign promos"
        );
        let all_template = PromoCampaignTemplate {
            categories: vec!["stickers".to_string(), "keys".to_string()],
            ..PromoCampaignTemplate::default()
        };
        let candidates =
            world.template_candidates(&all_template, None, &BTreeSet::new(), world.world_time_ms);
        assert!(!candidates.is_empty());
        assert!(
            candidates
                .iter()
                .all(|sku| world.is_sku_promo_eligible(sku))
        );
        assert!(candidates.iter().all(|sku| !sku.starts_with("key-")));
    }

    #[test]
    fn template_candidates_excludes_virtual_effective_full_state() {
        let mut world = load_virtual_world();
        assert!(world.vault_virtual_stock_enabled());
        let category = "stickers".to_string();
        let active: BTreeSet<String> = world
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(world.world_time_ms))
            .map(|promo| promo.sku.clone())
            .collect();
        let mut open_skus: VecDeque<String> = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                meta.category == category
                    && !active.contains(*sku)
                    && world.vault_effective_intake_state(sku) != IntakeState::Full
            })
            .map(|(sku, _)| sku.clone())
            .collect();
        let full_sku = open_skus.pop_front().expect("open virtual sticker SKU");
        let keep_open = open_skus
            .pop_front()
            .expect("second open virtual sticker SKU");
        let hard = world.vault_hard_cap_units(&full_sku).max(1);
        world.vault.stock_units.insert(full_sku.clone(), hard);
        world.vault_ensure_sku_state(&full_sku).intake_state = IntakeState::Full;
        assert_eq!(
            world.vault_effective_intake_state(&full_sku),
            IntakeState::Full
        );
        let template = PromoCampaignTemplate {
            categories: vec![category],
            ..PromoCampaignTemplate::default()
        };
        let candidates =
            world.template_candidates(&template, None, &BTreeSet::new(), world.world_time_ms);
        assert!(
            !candidates.contains(&full_sku),
            "effective Full virtual SKU must be excluded from campaign candidates"
        );
        assert!(
            candidates.contains(&keep_open),
            "open virtual SKU should remain a candidate"
        );
    }

    #[test]
    fn template_candidates_skip_scarce_and_finite_and_campaign_restock_is_noop() {
        let mut world = load_virtual_world();
        assert!(world.vault_virtual_stock_enabled());
        let category = "stickers".to_string();
        let active: BTreeSet<String> = world
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(world.world_time_ms))
            .map(|promo| promo.sku.clone())
            .collect();
        let mut open_skus: VecDeque<String> = world
            .catalog
            .skus
            .iter()
            .filter(|(sku, meta)| {
                meta.category == category
                    && !active.contains(*sku)
                    && !world.vault_finite_or_scarce_supply(sku)
                    && world.vault_stock_units(sku) > 0
            })
            .map(|(sku, _)| sku.clone())
            .collect();
        let scarce_sku = open_skus.pop_front().expect("open sticker SKU");
        let finite_sku = open_skus.pop_front().expect("second open sticker SKU");
        let keep_open = open_skus.pop_front().expect("third open sticker SKU");
        world
            .market
            .supply_tiers
            .insert(scarce_sku.clone(), SupplyTier::Scarce);
        world
            .market
            .supply_tiers
            .insert(finite_sku.clone(), SupplyTier::Finite);
        assert!(world.vault_finite_supply(&finite_sku));
        assert!(world.vault_finite_or_scarce_supply(&scarce_sku));
        assert_eq!(world.vault_stock_units(&finite_sku), 0);

        let template = PromoCampaignTemplate {
            categories: vec![category],
            ..PromoCampaignTemplate::default()
        };
        let candidates =
            world.template_candidates(&template, None, &BTreeSet::new(), world.world_time_ms);
        assert!(
            !candidates.contains(&scarce_sku),
            "scarce tier must be excluded from campaign candidates"
        );
        assert!(
            !candidates.contains(&finite_sku),
            "tier-0 finite SKU must be excluded from campaign candidates"
        );
        assert!(candidates.contains(&keep_open));

        let now = world.world_time_ms;
        let scarce_before = world.vault_stock_units(&scarce_sku);
        let finite_before = world.vault_stock_units(&finite_sku);
        assert_eq!(world.ensure_campaign_stock(&scarce_sku, now), 0);
        assert_eq!(world.ensure_campaign_stock(&finite_sku, now), 0);
        assert_eq!(world.vault_stock_units(&scarce_sku), scarce_before);
        assert_eq!(world.vault_stock_units(&finite_sku), finite_before);
    }

    #[test]
    fn virtual_price_filtered_candidates_match_naive_catalog_scan() {
        let world = load_virtual_world();
        let template = PromoCampaignTemplate {
            categories: vec!["stickers".to_string()],
            min_price_cents: Some(50),
            max_price_cents: Some(500),
            ..PromoCampaignTemplate::default()
        };
        let candidates =
            world.template_candidates(&template, None, &BTreeSet::new(), world.world_time_ms);
        let active: BTreeSet<&str> = world
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(world.world_time_ms))
            .map(|promo| promo.sku.as_str())
            .collect();
        let mut expected = Vec::new();
        for (sku, meta) in &world.catalog.skus {
            if meta.category != "stickers"
                || !world.catalog.sku_meta_is_tradable(meta)
                || active.contains(sku.as_str())
                || world.vault_effective_intake_state(sku) == IntakeState::Full
            {
                continue;
            }
            let derived = world.derived_market_state(sku).expect("derived");
            let sale = crate::vault::pricing::sku_normal_sale_from_reference(
                &world,
                sku,
                None,
                derived.reference_cents,
            )
            .expect("sale");
            if (50..=500).contains(&sale) {
                expected.push(sku.clone());
            }
        }
        assert!(!expected.is_empty());
        assert_eq!(candidates, expected);
    }

    #[test]
    fn campaign_fast_reference_matches_market_reference_across_ticks() {
        let mut world = load_virtual_world();
        let sample: Vec<String> = world.catalog.skus.keys().take(128).cloned().collect();
        for round in 0..2 {
            if round == 1 {
                world.advance_ticks(2);
            }
            let context = crate::valuation::dynamics::DerivedBaselineContext::for_world(&world);
            let mut compared = 0usize;
            for sku in &sample {
                let fast = world.campaign_reference_and_fvm_fast(&context, sku);
                let expected = world.market_reference_and_fvm(sku);
                match (fast, expected) {
                    (Ok(fast), Ok(expected)) => {
                        assert_eq!(fast, expected, "fast reference mismatch for {sku}");
                        compared += 1;
                    }
                    (Err(_), Err(_)) => {}
                    (fast, expected) => {
                        panic!("fast/expected error mismatch for {sku}: {fast:?} vs {expected:?}")
                    }
                }
            }
            assert!(compared > 0, "sample must resolve reference values");
        }
    }

    #[test]
    fn virtual_collection_filter_matches_second_candidate_scan() {
        let world = load_virtual_world();
        let template = PromoCampaignTemplate {
            kind: "collection_spotlight".to_string(),
            ..PromoCampaignTemplate::default()
        };
        let baseline = crate::vault::intake::caps::cached_vault_virtual_baseline(
            &world.catalog,
            &world.market,
            &world.rules,
            world.seed,
        );
        let (probe, collections) = world.template_candidates_virtual(
            &template,
            None,
            &BTreeSet::new(),
            world.world_time_ms,
            &baseline,
        );
        let collection = collections
            .iter()
            .next()
            .expect("at least one candidate collection")
            .to_string();
        let mut filtered = probe;
        filtered.retain(|sku| {
            baseline
                .sku_baseline(sku)
                .and_then(|entry| entry.collection.as_deref())
                == Some(collection.as_str())
        });
        let expected = world
            .template_candidates_virtual(
                &template,
                Some(&collection),
                &BTreeSet::new(),
                world.world_time_ms,
                &baseline,
            )
            .0;
        assert!(!expected.is_empty());
        assert_eq!(filtered, expected);
    }

    #[test]
    fn collection_scoped_templates_require_a_valid_collection() {
        let spotlight = PromoCampaignTemplate {
            kind: "collection_spotlight".to_string(),
            ..PromoCampaignTemplate::default()
        };
        assert!(super::missing_required_valid_collection(
            &spotlight, true, true
        ));
        assert!(!super::missing_required_valid_collection(
            &spotlight, false, true
        ));
        assert!(!super::missing_required_valid_collection(
            &spotlight, true, false
        ));

        let explicit_collection = PromoCampaignTemplate {
            kind: "flash_sale".to_string(),
            collections: vec!["collection-a".to_string()],
            ..PromoCampaignTemplate::default()
        };
        assert!(super::missing_required_valid_collection(
            &explicit_collection,
            true,
            true
        ));

        // Category-wide templates may fall back to mixed candidates when no
        // single collection reaches the minimum featured count.
        let category_wide = PromoCampaignTemplate {
            kind: "sticker_boom".to_string(),
            categories: vec!["stickers".to_string()],
            ..PromoCampaignTemplate::default()
        };
        assert!(!super::missing_required_valid_collection(
            &category_wide,
            true,
            true
        ));
    }

    #[test]
    fn campaign_creation_skips_containers_without_safe_promo_discount() {
        let mut world = load_virtual_world_with_container_seed(Some(1));
        world.vault.promos.clear();
        world.vault.promo_campaigns.clear();
        world.vault.promo_overhangs.clear();
        world.vault.next_campaign_serial = 1;
        world.vault.next_promo_serial = 1;
        let template = PromoCampaignTemplate {
            kind: "capsule_case_sale".to_string(),
            categories: vec!["cases_capsules".to_string()],
            featured_skus_range: vec![4, 5],
            discount_range_bps: vec![2_500, 3_000],
            duration_range_ms: vec![21_600_000, 43_200_000],
            ..PromoCampaignTemplate::default()
        };
        let mut index = super::super::rotate::CampaignLeftIndex::new(&world);
        let now = world.world_time_ms;
        let created = world.create_campaign_from_template(
            &template,
            now,
            now,
            &BTreeSet::new(),
            8,
            &mut index,
        );
        assert!(
            created.is_none(),
            "campaign with only unsafe container discounts must be skipped"
        );
        assert_eq!(world.vault.next_campaign_serial, 1);
        assert_eq!(world.vault.next_promo_serial, 1);
        assert!(world.vault.promo_campaigns.is_empty());
        assert!(world.vault.promos.is_empty());
    }
}
