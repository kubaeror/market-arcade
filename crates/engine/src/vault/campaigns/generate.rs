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

impl World {
    pub(super) fn vault_promo_templates(&self) -> Vec<PromoCampaignTemplate> {
        self.world_events.content.promo_campaigns.clone()
    }

    pub(super) fn active_campaign_kinds(&self, now_ms: i64) -> BTreeSet<String> {
        self.vault
            .promo_campaigns
            .iter()
            .filter(|campaign| self.vault_campaign_state(campaign, now_ms) == "active")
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
        &self,
        template: &PromoCampaignTemplate,
        rng: &mut StreamRng,
        candidates: &[String],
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
            let mut collections: BTreeSet<String> = BTreeSet::new();
            for sku in candidates {
                if let Some(meta) = self.catalog.sku(sku)
                    && let Some(collection) = &meta.collection
                {
                    collections.insert(collection.clone());
                }
            }
            let mut collections: Vec<String> = collections.into_iter().collect();
            if collections.is_empty() {
                return None;
            }
            rng.shuffle(&mut collections);
            return collections.first().cloned();
        }
        None
    }

    pub(super) fn template_candidates(
        &self,
        template: &PromoCampaignTemplate,
        collection: Option<&str>,
        excluded_skus: &BTreeSet<String>,
        now_ms: i64,
    ) -> Vec<String> {
        let mut out = Vec::new();
        for (sku, meta) in &self.catalog.skus {
            if !self.is_sku_promo_eligible(sku) {
                continue;
            }
            if !template.categories.is_empty()
                && !template.categories.iter().any(|c| c == &meta.category)
            {
                continue;
            }
            if let Some(collection) = collection {
                if meta.collection.as_deref() != Some(collection) {
                    continue;
                }
            } else if !template.collections.is_empty()
                && !meta
                    .collection
                    .as_ref()
                    .is_some_and(|c| template.collections.contains(c))
            {
                continue;
            }
            if excluded_skus.contains(sku)
                || self
                    .vault
                    .promos
                    .iter()
                    .any(|promo| promo.sku == *sku && promo.is_active(now_ms))
                || self.vault_effective_intake_state(sku) == crate::vault::state::IntakeState::Full
            {
                continue;
            }
            if template.max_price_cents.is_some() || template.min_price_cents.is_some() {
                let Ok(market_quote) = self.quote(sku, None) else {
                    continue;
                };
                let Ok(sale) = crate::vault::pricing::sku_normal_sale_from_reference(
                    self,
                    sku,
                    None,
                    market_quote.reference_price_cents,
                ) else {
                    continue;
                };
                if template.max_price_cents.is_some_and(|max| sale > max) {
                    continue;
                }
                if template.min_price_cents.is_some_and(|min| sale < min) {
                    continue;
                }
            }
            out.push(sku.clone());
        }
        out
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(super) fn create_campaign_from_template(
        &mut self,
        template: &PromoCampaignTemplate,
        start_at_ms: i64,
        now_ms: i64,
        excluded_skus: &BTreeSet<String>,
        max_promos: usize,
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
        let mut probe = self.template_candidates(template, None, excluded_skus, now_ms);
        let collection = self.resolve_campaign_collection(template, &mut rng, &probe);
        if collection.is_some() {
            probe =
                self.template_candidates(template, collection.as_deref(), excluded_skus, now_ms);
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
        let featured: Vec<String> = probe.into_iter().take(wanted).collect();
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
        for promo in promos {
            let active = promo.is_active(now_ms);
            let sku = promo.sku.clone();
            if active {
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
                self.cancel_bot_wanted_ads_above_price(&sku, limit, now_ms);
                self.cancel_bot_buy_orders_above_price(&sku, limit, now_ms);
            }
            if active {
                self.market_maker_on_promo_change(&sku, now_ms);
            }
        }
        if self.vault.promos.len() > MAX_PROMO_RECORDS {
            let overflow = self.vault.promos.len() - MAX_PROMO_RECORDS;
            self.vault.promos.drain(0..overflow);
        }
        self.prune_campaign_records();
        Some(campaign_id)
    }

    pub(super) fn prune_campaign_records(&mut self) {
        let now = self.world_time_ms;
        while self.vault.promo_campaigns.len() > MAX_CAMPAIGN_RECORDS {
            let oldest_ended = self
                .vault
                .promo_campaigns
                .iter()
                .enumerate()
                .filter(|(_, campaign)| self.vault_campaign_state(campaign, now) == "ended")
                .min_by_key(|(_, campaign)| (campaign.ends_at_ms, campaign.id.clone()))
                .map(|(index, _)| index);
            let remove_index = oldest_ended.unwrap_or(0);
            let removed = self.vault.promo_campaigns.remove(remove_index);
            self.vault
                .promos
                .retain(|promo| promo.campaign_id.as_deref() != Some(removed.id.as_str()));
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
        assert!(candidates.first().is_some());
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
}
