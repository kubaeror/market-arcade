//! Deterministic hero campaign generation, rotation and featured stock top-up.

use std::collections::BTreeSet;

use domain::rng::StreamRng;

use super::MAX_CAMPAIGN_RECORDS;
use crate::mib::MibSignal;
use crate::vault::pricing::{pattern_for, wear_band};
use crate::vault::promos::MAX_PROMO_RECORDS;
use crate::vault::state::{HOUSE_RETAIL_ACTOR, Promo, PromoCampaign};
use crate::world::World;
use crate::world_events::content::PromoCampaignTemplate;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn range_bounds(values: &[u64], fallback: (u64, u64)) -> (u64, u64) {
    let lo = values.first().copied().unwrap_or(fallback.0);
    let hi = values.get(1).copied().unwrap_or(fallback.1);
    if lo <= hi { (lo, hi) } else { (hi, lo) }
}

fn roll_range(rng: &mut StreamRng, lo: u64, hi: u64) -> u64 {
    if hi <= lo {
        return lo;
    }
    let span = i64::try_from(hi.saturating_sub(lo).saturating_add(1)).unwrap_or(i64::MAX);
    lo.saturating_add(u64::try_from(rng.range_i64(0, span.max(1))).unwrap_or(0))
}

impl World {
    fn vault_promo_templates(&self) -> Vec<PromoCampaignTemplate> {
        self.world_events.content.promo_campaigns.clone()
    }

    fn active_campaign_kinds(&self, now_ms: i64) -> BTreeSet<String> {
        self.vault
            .promo_campaigns
            .iter()
            .filter(|campaign| self.vault_campaign_state(campaign, now_ms) == "active")
            .map(|campaign| campaign.kind.clone())
            .collect()
    }

    /// Picks a weighted template excluding campaign kinds already active
    /// (or upcoming when requested).
    fn pick_campaign_template(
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

    /// Ensures featured stock exists for a campaign SKU via normal House
    /// supply top-ups (bounded by category caps). Returns added units.
    pub(crate) fn ensure_campaign_stock(&mut self, sku: &str, now_ms: i64) -> u64 {
        let Some(meta) = self.catalog.sku(sku).cloned() else {
            return 0;
        };
        let current = self.vault_stock_units(sku);
        let configured_target = if meta.stackable {
            self.rules.promos.campaign_restock_stackable_target.max(1)
        } else {
            self.rules.promos.campaign_restock_unique_target.max(1)
        };
        // Never top up past the soft-cap boundary: campaign stock must stay
        // buyback-eligible rather than pushing featured SKUs into FULL.
        let soft = self.vault_soft_cap_units(sku);
        let target = configured_target.min(soft.saturating_sub(1).max(1)).max(1);
        if current >= target {
            return 0;
        }
        let status = self.vault_category_cap_status(&meta.category);
        let cap_room = status.max_units.saturating_sub(status.units);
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
            let meta_min = meta.min_float_micro.unwrap_or(0).clamp(0, 1_000_000);
            let meta_max = meta
                .max_float_micro
                .unwrap_or(1_000_000)
                .clamp(0, 1_000_000);
            let (band_min, band_max) = wear_band(meta.wear.as_deref());
            let lo = meta_min.max(band_min).min(1_000_000);
            let hi = meta_max.min(band_max).max(lo);
            while deficit > 0 {
                let float_micro = rng.range_i64(lo, hi.saturating_add(1)).clamp(0, 1_000_000);
                let pattern_seed = rng.next_u32();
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
                let (tier, label) = pattern_for(self, sku, pattern_seed);
                if let Some(instance) = self.inventory.instances.get_mut(&id) {
                    instance.pattern_seed = Some(pattern_seed);
                    instance.pattern_tier = tier;
                    instance.pattern_label = label;
                }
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

    fn template_candidates(
        &self,
        template: &PromoCampaignTemplate,
        collection: Option<&str>,
        excluded_skus: &BTreeSet<String>,
    ) -> Vec<String> {
        let mut out = Vec::new();
        let now = self.world_time_ms;
        for (sku, meta) in &self.catalog.skus {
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
                    .any(|promo| promo.sku == *sku && promo.is_active(now))
            {
                continue;
            }
            if template.max_price_cents.is_some() || template.min_price_cents.is_some() {
                let Ok(sale) = crate::vault::pricing::sku_normal_sale_cents(self, sku, None) else {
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
    fn create_campaign_from_template(
        &mut self,
        template: &PromoCampaignTemplate,
        start_at_ms: i64,
        now_ms: i64,
        excluded_skus: &BTreeSet<String>,
    ) -> Option<String> {
        let promos_cfg = self.rules.promos.clone();
        let serial = self.vault.next_campaign_serial;
        let campaign_id = format!("camp_{serial:08}");
        let mut rng = StreamRng::derive(self.seed, "vault_campaign_template", serial);
        let mut probe = self.template_candidates(template, None, excluded_skus);
        let collection = self.resolve_campaign_collection(template, &mut rng, &probe);
        if collection.is_some() {
            probe = self.template_candidates(template, collection.as_deref(), excluded_skus);
        }
        if probe.is_empty() {
            return None;
        }
        let (feat_lo, feat_hi) = range_bounds(&template.featured_skus_range, (4, 5));
        let (cfg_lo, cfg_hi) = range_bounds(&promos_cfg.featured_skus_range, (4, 5));
        let lo = feat_lo.max(cfg_lo).max(1);
        let hi = feat_hi.min(cfg_hi).max(lo);
        let wanted = usize::try_from(roll_range(&mut rng, lo, hi))
            .unwrap_or(4)
            .max(1);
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
        // Roll duration clamped to both template and config ranges.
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
            if active_now && let Some(state) = self.vault.skus.get_mut(sku) {
                state.last_promo_at_ms = Some(now_ms);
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
            collection: collection.clone(),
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
        self.vault.promo_campaigns.push(campaign);
        for promo in promos {
            if promo.is_active(now_ms) {
                self.emit_mib(MibSignal::DemandSignal {
                    sku: Some(promo.sku.clone()),
                    qty: 0,
                    gross_cents: 0,
                    side: None,
                    source: format!("vault_campaign_{}", promo.kind),
                    strength_bps: i64::try_from(promo.discount_bps / 5)
                        .unwrap_or(0)
                        .min(2_000),
                });
                self.emit_mib(MibSignal::AttentionSignal {
                    sku: Some(promo.sku.clone()),
                    score_bps: 5_000,
                    reason: "vault_campaign".to_string(),
                    related_id: Some(promo.id.clone()),
                });
            }
            self.vault.promos.push(promo);
        }
        if self.vault.promos.len() > MAX_PROMO_RECORDS {
            let overflow = self.vault.promos.len() - MAX_PROMO_RECORDS;
            self.vault.promos.drain(0..overflow);
        }
        self.prune_campaign_records();
        Some(campaign_id)
    }

    fn prune_campaign_records(&mut self) {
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
    }

    /// Ends a campaign early (used only to make room for a boom tie-in) and
    /// shortens its live promo windows so API stock stays truthful.
    fn end_campaign_early(&mut self, campaign_id: &str, now_ms: i64) {
        if let Some(campaign) = self
            .vault
            .promo_campaigns
            .iter_mut()
            .find(|campaign| campaign.id == campaign_id)
            && campaign.ended_early_ms.is_none()
        {
            campaign.ended_early_ms = Some(now_ms);
        }
        for promo in &mut self.vault.promos {
            if promo.campaign_id.as_deref() == Some(campaign_id) {
                promo.end_at_ms = promo.end_at_ms.min(now_ms);
            }
        }
    }

    /// Ensures a hero campaign is live for an active boom; returns its id.
    pub fn ensure_campaign_for_boom(&mut self, boom_kind: &str, now_ms: i64) -> Option<String> {
        let templates = self.vault_promo_templates();
        if templates.is_empty() {
            return None;
        }
        if let Some(campaign) = self.vault.promo_campaigns.iter().find(|campaign| {
            campaign.boom_kinds.iter().any(|kind| kind == boom_kind)
                && self.vault_campaign_state(campaign, now_ms) == "active"
        }) {
            return Some(campaign.id.clone());
        }
        if let Some(upcoming) = self
            .vault
            .promo_campaigns
            .iter()
            .find(|campaign| {
                campaign.boom_kinds.iter().any(|kind| kind == boom_kind)
                    && self.vault_campaign_state(campaign, now_ms) == "upcoming"
            })
            .cloned()
        {
            let duration = upcoming
                .ends_at_ms
                .saturating_sub(upcoming.starts_at_ms)
                .max(self.rules.tick_ms.max(1));
            let new_start = now_ms;
            let new_end = now_ms.saturating_add(duration);
            if let Some(stored) = self
                .vault
                .promo_campaigns
                .iter_mut()
                .find(|campaign| campaign.id == upcoming.id)
            {
                stored.starts_at_ms = new_start;
                stored.ends_at_ms = new_end;
                stored.created_at_ms = now_ms;
            }
            for promo in &mut self.vault.promos {
                if promo.campaign_id.as_deref() == Some(upcoming.id.as_str()) {
                    promo.start_at_ms = new_start;
                    promo.end_at_ms = new_end;
                    if let Some(state) = self.vault.skus.get_mut(&promo.sku) {
                        state.last_promo_at_ms = Some(now_ms);
                    }
                }
            }
            return Some(upcoming.id);
        }
        let template = templates
            .iter()
            .find(|template| template.boom_kinds.iter().any(|kind| kind == boom_kind))
            .cloned()?;
        let active: Vec<(String, i64, Vec<String>)> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| self.vault_campaign_state(campaign, now_ms) == "active")
            .map(|campaign| {
                (
                    campaign.id.clone(),
                    campaign.ends_at_ms,
                    campaign.boom_kinds.clone(),
                )
            })
            .collect();
        let active_boom_kinds: BTreeSet<String> = self
            .world_events
            .active_booms
            .iter()
            .filter(|boom| now_ms >= boom.started_at_ms && now_ms < boom.ends_at_ms)
            .map(|boom| boom.kind.clone())
            .collect();
        let max_hero = usize::from(self.rules.promos.max_hero_campaigns.max(1));
        let mut active = active;
        while active.len() >= max_hero {
            let victim = active
                .iter()
                .filter(|(_, _, boom_kinds)| {
                    !boom_kinds
                        .iter()
                        .any(|kind| active_boom_kinds.contains(kind))
                })
                .min_by_key(|(id, ends, _)| (*ends, id.clone()))
                .map(|(id, _, _)| id.clone());
            let victim = victim?;
            self.end_campaign_early(&victim, now_ms);
            active.retain(|(id, _, _)| id != &victim);
        }
        let mut excluded_skus = BTreeSet::new();
        for campaign in &self.vault.promo_campaigns {
            if self.vault_campaign_state(campaign, now_ms) != "ended" {
                for sku in &campaign.featured_skus {
                    excluded_skus.insert(sku.clone());
                }
            }
        }
        self.create_campaign_from_template(&template, now_ms, now_ms, &excluded_skus)
    }

    /// Deterministic campaign maintenance: marks exhausted campaigns ended,
    /// maintains 4–5+ active hero campaigns, boom tie-ins and one upcoming
    /// campaign. Pure and safe to call at hydration and every vault tick.
    #[allow(clippy::too_many_lines)]
    pub fn ensure_vault_campaigns(&mut self) {
        let now = self.world_time_ms;
        // Mark sold-out active campaigns as ended.
        let exhausted: Vec<String> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| campaign.window_active(now))
            .filter(|campaign| self.vault_campaign_stock(campaign).1 == 0)
            .map(|campaign| campaign.id.clone())
            .collect();
        for campaign_id in exhausted {
            if let Some(campaign) = self
                .vault
                .promo_campaigns
                .iter_mut()
                .find(|campaign| campaign.id == campaign_id)
            {
                campaign.ended_early_ms = Some(now);
            }
        }
        let templates = self.vault_promo_templates();
        if templates.is_empty() {
            return;
        }
        // 1) Boom tie-in campaigns run simultaneously with active booms.
        let active_boom_kinds: Vec<String> = self
            .world_events
            .active_booms
            .iter()
            .filter(|boom| now >= boom.started_at_ms && now < boom.ends_at_ms)
            .map(|boom| boom.kind.clone())
            .collect();
        for boom_kind in active_boom_kinds {
            let _ = self.ensure_campaign_for_boom(&boom_kind, now);
        }
        let promos_cfg = self.rules.promos.clone();
        let hero_min = usize::from(promos_cfg.hero_min_active.max(1));
        let hero_target = usize::from(
            promos_cfg
                .hero_target_active
                .max(promos_cfg.hero_min_active)
                .min(promos_cfg.max_hero_campaigns.max(1)),
        );
        let target = hero_target.max(hero_min);
        // 2) Fill active hero campaigns up to target.
        loop {
            let active = self
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| self.vault_campaign_state(campaign, now) == "active")
                .count();
            if active >= target {
                break;
            }
            let excluded = self.active_campaign_kinds(now);
            let mut rng = StreamRng::derive(
                self.seed,
                "vault_campaign_schedule",
                self.vault
                    .next_campaign_serial
                    .wrapping_mul(0x9E37_79B9_7F4A_7C15),
            );
            let Some(template) = Self::pick_campaign_template(&mut rng, &templates, &excluded)
            else {
                break;
            };
            let excluded_skus: BTreeSet<String> = self
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| self.vault_campaign_state(campaign, now) != "ended")
                .flat_map(|campaign| campaign.featured_skus.iter().cloned())
                .collect();
            if self
                .create_campaign_from_template(&template, now, now, &excluded_skus)
                .is_none()
            {
                break;
            }
        }
        // 3) Keep scheduled upcoming campaigns visible for countdowns.
        let desired_upcoming = usize::from(promos_cfg.upcoming_campaigns.min(2));
        if desired_upcoming > 0 {
            let active_end = self
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| self.vault_campaign_state(campaign, now) == "active")
                .map(|campaign| campaign.ends_at_ms)
                .min();
            let upcoming = self
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| self.vault_campaign_state(campaign, now) == "upcoming")
                .count();
            if let Some(start_at) = active_end
                && upcoming < desired_upcoming
            {
                let mut excluded = self.active_campaign_kinds(now);
                for campaign in &self.vault.promo_campaigns {
                    if self.vault_campaign_state(campaign, now) == "upcoming" {
                        excluded.insert(campaign.kind.clone());
                    }
                }
                let mut rng = StreamRng::derive(
                    self.seed,
                    "vault_campaign_upcoming",
                    self.vault
                        .next_campaign_serial
                        .wrapping_mul(0x9E37_79B9_7F4A_7C15),
                );
                if let Some(template) =
                    Self::pick_campaign_template(&mut rng, &templates, &excluded)
                {
                    let excluded_skus: BTreeSet<String> = self
                        .vault
                        .promo_campaigns
                        .iter()
                        .filter(|campaign| self.vault_campaign_state(campaign, now) != "ended")
                        .flat_map(|campaign| campaign.featured_skus.iter().cloned())
                        .collect();
                    let start = start_at.max(now);
                    let _ =
                        self.create_campaign_from_template(&template, start, now, &excluded_skus);
                }
            }
        }
        // Hard cap: never expose more than max_hero_campaigns active hero
        // campaigns even if several booms tie in simultaneously.
        let max_hero = usize::from(self.rules.promos.max_hero_campaigns.max(1));
        loop {
            let active: Vec<(String, i64, Vec<String>)> = self
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| self.vault_campaign_state(campaign, now) == "active")
                .map(|campaign| {
                    (
                        campaign.id.clone(),
                        campaign.ends_at_ms,
                        campaign.boom_kinds.clone(),
                    )
                })
                .collect();
            if active.len() <= max_hero {
                break;
            }
            let active_boom_kinds: BTreeSet<String> = self
                .world_events
                .active_booms
                .iter()
                .filter(|boom| now >= boom.started_at_ms && now < boom.ends_at_ms)
                .map(|boom| boom.kind.clone())
                .collect();
            let victim = active
                .iter()
                .filter(|(_, _, boom_kinds)| {
                    !boom_kinds
                        .iter()
                        .any(|kind| active_boom_kinds.contains(kind))
                })
                .min_by_key(|(id, ends, _)| (*ends, id.clone()))
                .or_else(|| {
                    active
                        .iter()
                        .min_by_key(|(id, ends, _)| (*ends, id.clone()))
                })
                .map(|(id, _, _)| id.clone());
            if let Some(victim) = victim {
                self.end_campaign_early(&victim, now);
            } else {
                break;
            }
        }
        self.prune_campaign_records();
    }
}
