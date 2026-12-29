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
        use crate::util::{FastHashMap, FastHashSet};
        use crate::vault::state::IntakeState;
        use crate::vault::virtual_stock::intake_state_for_target;

        let collect_collections = collection.is_none()
            && (template.kind.contains("collection") || template.collections.is_empty())
            && template.collections.len() <= 1;
        let active_promo_skus: FastHashSet<&str> = self
            .vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now_ms))
            .map(|promo| promo.sku.as_str())
            .collect();
        let excluded_set: FastHashSet<&str> = excluded_skus.iter().map(String::as_str).collect();
        let vault_states: FastHashMap<&str, IntakeState> = self
            .vault
            .skus
            .iter()
            .map(|(sku, state)| (sku.as_str(), state.intake_state))
            .collect();
        let stock_overrides: FastHashMap<&str, u64> = self
            .vault
            .stock_units
            .iter()
            .map(|(sku, qty)| (sku.as_str(), *qty))
            .collect();
        let has_price_filter =
            template.max_price_cents.is_some() || template.min_price_cents.is_some();
        let market_skus: FastHashSet<&str> = if has_price_filter {
            self.market.skus.keys().map(String::as_str).collect()
        } else {
            FastHashSet::default()
        };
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
            if excluded_set.contains(sku) || active_promo_skus.contains(sku) {
                continue;
            }
            let state = if let Some(&state) = vault_states.get(sku) {
                state
            } else if let Some(&stock) = stock_overrides.get(sku) {
                intake_state_for_target(&self.rules.vault, entry.target_units_micro, stock)
            } else {
                entry.state
            };
            if state == IntakeState::Full {
                continue;
            }
            if has_price_filter {
                if !entry.has_seed {
                    continue;
                }
                let untouched_vault =
                    !vault_states.contains_key(sku) && !stock_overrides.contains_key(sku);
                let price_ok = if untouched_vault && !market_skus.contains(sku) {
                    let low_sale = entry.untouched_sale_low_cents;
                    let high_sale = entry.untouched_sale_high_cents;
                    if template.max_price_cents.is_some_and(|max| low_sale > max)
                        || template.min_price_cents.is_some_and(|min| high_sale < min)
                    {
                        false
                    } else if template.min_price_cents.is_none_or(|min| low_sale >= min)
                        && template.max_price_cents.is_none_or(|max| high_sale <= max)
                    {
                        true
                    } else {
                        let Ok(derived) = self.derived_market_state(sku) else {
                            continue;
                        };
                        let sale = crate::vault::pricing::round_bps(
                            derived.reference_cents.max(1),
                            entry.untouched_sale_bps.max(1),
                        )
                        .max(self.rules.vault.pricing.min_sale_cents.max(1));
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
                        .max(self.rules.vault.pricing.min_sale_cents.max(1))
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
        if available_slots < usize::try_from(lo).unwrap_or(usize::MAX) {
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
        let (mut probe, collections) = if let Some(baseline) = baseline {
            self.template_candidates_virtual(template, None, excluded_skus, now_ms, baseline)
        } else {
            self.template_candidates_with_collections_catalog(template, None, excluded_skus, now_ms)
        };
        let collection = Self::resolve_campaign_collection(template, &mut rng, &collections);
        if collection.is_some() {
            probe = if let Some(baseline) = baseline {
                self.template_candidates_virtual(
                    template,
                    collection.as_deref(),
                    excluded_skus,
                    now_ms,
                    baseline,
                )
                .0
            } else {
                self.template_candidates_with_collections_catalog(
                    template,
                    collection.as_deref(),
                    excluded_skus,
                    now_ms,
                )
                .0
            };
        }
        if probe.is_empty() {
            return None;
        }
        let rolled = usize::try_from(roll_range(&mut rng, lo, hi))
            .unwrap_or(4)
            .max(1);
        let lo_usize = usize::try_from(lo).unwrap_or(1).max(1);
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
        let mut promos = Vec::new();
        let mut featured_skus = Vec::new();
        for sku in &featured {
            let _ = self.ensure_campaign_stock(sku, now_ms);
            let stock = self.vault_stock_units(sku).max(1);
            let base_qty = stock.min(max_qty).max(1);
            let qty_limit = u64::try_from(crate::valuation::mul_div_sat(
                i64::try_from(base_qty).unwrap_or(1),
                standard_multiplier,
                1_000_000,
            ))
            .unwrap_or(base_qty)
            .clamp(1, max_qty);
            let discount = roll_range(&mut rng, disc_lo, disc_hi).min(9_000);
            let promo_serial = self.vault.next_promo_serial;
            let promo_id = format!("promo_{promo_serial:08}");
            self.vault.next_promo_serial = promo_serial.saturating_add(1);
            if active_now {
                self.vault_ensure_sku_state(sku).last_promo_at_ms = Some(now_ms);
            }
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
            featured_skus.push(sku.clone());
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
    use crate::vault::virtual_stock::VIRTUAL_STOCK_SKU_THRESHOLD;
    use crate::world::initialize_new_world;

    fn load_virtual_world() -> crate::world::World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text = std::fs::read_to_string(data_dir.join("catalog.json"))
            .expect("read repository catalog");
        let mut catalog = parse_catalog(&catalog_text).expect("catalog parses");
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
}
