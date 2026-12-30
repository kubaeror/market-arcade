//! Campaign rotation, boom tie-ins, natural promo activation and cap
//! enforcement for the deterministic vault tick.

use std::collections::{BTreeMap, BTreeSet};

use domain::rng::StreamRng;

use crate::mib::MibSignal;
use crate::util::FastHashMap;
use crate::vault::promos::PromoBuyCap;
use crate::vault::state::PromoCampaign;
use crate::world::World;
use crate::world_events::content::PromoCampaignTemplate;

/// Per-tick index of each campaign's summed remaining eligible promo units,
/// built once and refreshed only when campaigns/promos are created or pruned.
pub(super) struct CampaignLeftIndex {
    left: FastHashMap<String, u64>,
}

impl CampaignLeftIndex {
    pub(super) fn new(world: &World) -> Self {
        let mut index = Self {
            left: FastHashMap::default(),
        };
        index.rebuild(world);
        index
    }

    pub(super) fn rebuild(&mut self, world: &World) {
        self.left.clear();
        for promo in &world.vault.promos {
            let Some(campaign_id) = promo.campaign_id.as_deref() else {
                continue;
            };
            if !world.is_sku_promo_eligible(&promo.sku) {
                continue;
            }
            let entry = self.left.entry(campaign_id.to_string()).or_insert(0);
            *entry = entry.saturating_add(promo.remaining());
        }
    }

    pub(super) fn left(&self, campaign_id: &str) -> u64 {
        self.left.get(campaign_id).copied().unwrap_or(0)
    }

    pub(super) fn remove_campaign(&mut self, campaign_id: &str) {
        self.left.remove(campaign_id);
    }
}

pub(super) fn campaign_state_with_left(
    campaign: &PromoCampaign,
    now_ms: i64,
    left: u64,
) -> &'static str {
    if campaign.ended_early_ms.is_some() || now_ms >= campaign.ends_at_ms || left == 0 {
        "ended"
    } else if now_ms < campaign.starts_at_ms {
        "upcoming"
    } else {
        "active"
    }
}

impl World {
    /// Counts promo records that are live now or scheduled in the future
    /// (not ended/exhausted) — used to enforce the global `max_concurrent` cap.
    #[must_use]
    pub fn vault_live_promo_count(&self, now_ms: i64) -> usize {
        self.vault
            .promos
            .iter()
            .filter(|promo| {
                promo.end_at_ms > now_ms
                    && promo.remaining() > 0
                    && self.is_sku_promo_eligible(&promo.sku)
            })
            .count()
    }

    /// Counts currently active promo records at `now_ms`.
    #[must_use]
    pub fn vault_active_promo_count(&self, now_ms: i64) -> usize {
        self.vault
            .promos
            .iter()
            .filter(|promo| promo.is_active(now_ms) && self.is_sku_promo_eligible(&promo.sku))
            .count()
    }

    /// Marks naturally activated scheduled campaign promos with
    /// `last_promo_at_ms` and emits their demand/attention signals once.
    fn activate_scheduled_campaign_promos(&mut self, now_ms: i64, index: &CampaignLeftIndex) {
        let active_campaign_ids: BTreeMap<String, Option<String>> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| {
                campaign_state_with_left(campaign, now_ms, index.left(&campaign.id)) == "active"
            })
            .map(|campaign| (campaign.id.clone(), campaign.collection.clone()))
            .collect();
        let mut activated = Vec::new();
        for promo in &self.vault.promos {
            if !promo.is_active(now_ms) {
                continue;
            }
            let Some(campaign_id) = promo.campaign_id.as_deref() else {
                continue;
            };
            let Some(collection) = active_campaign_ids.get(campaign_id) else {
                continue;
            };
            let last = self
                .vault
                .skus
                .get(&promo.sku)
                .and_then(|state| state.last_promo_at_ms);
            if last.is_none_or(|last| last < promo.start_at_ms) {
                activated.push((promo.clone(), collection.clone()));
            }
        }
        let mut promo_caps: BTreeMap<String, i64> = BTreeMap::new();
        for (promo, collection) in activated {
            self.vault_ensure_sku_state(&promo.sku).last_promo_at_ms = Some(now_ms);
            if !self.seed_only
                && let Some(campaign_id) = promo.campaign_id.clone()
                && let Some(campaign) = self
                    .vault
                    .promo_campaigns
                    .iter()
                    .find(|campaign| campaign.id == campaign_id)
                    .cloned()
            {
                let _ = self.notify_all_profiles_once(
                    crate::world_events::StartNotifyScope::Campaign,
                    "promo_started",
                    &campaign_id,
                    &format!("Promo live: {}", campaign.title),
                    &campaign.subtitle,
                    now_ms,
                );
            }
            if !self.seed_only
                && let Ok(quote) = crate::vault::pricing::sku_quote(self, &promo.sku, None)
            {
                let limit = quote.sale_cents.max(1);
                promo_caps
                    .entry(promo.sku.clone())
                    .and_modify(|cap| *cap = (*cap).min(limit))
                    .or_insert(limit);
            }
            let signal_sku = collection.as_deref().map(Self::meta_collection_key);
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
        if !promo_caps.is_empty() {
            self.cancel_bot_wanted_ads_above_caps(&promo_caps, now_ms);
            self.cancel_bot_buy_orders_above_caps(&promo_caps, now_ms);
        }
    }

    /// Attempts weighted campaign templates (excluding already active kinds)
    /// until one has candidates and promo capacity, instead of stopping at the
    /// first failed template.
    #[allow(clippy::too_many_arguments)]
    fn try_create_campaign_with_templates(
        &mut self,
        templates: &[PromoCampaignTemplate],
        excluded_kinds: &mut BTreeSet<String>,
        start_at_ms: i64,
        now_ms: i64,
        excluded_skus: &BTreeSet<String>,
        max_promos: usize,
        index: &mut CampaignLeftIndex,
    ) -> bool {
        let label = if start_at_ms <= now_ms {
            "vault_campaign_schedule"
        } else {
            "vault_campaign_upcoming"
        };
        for attempt in 0..templates.len() {
            let salt = self
                .vault
                .next_campaign_serial
                .wrapping_mul(0x9E37_79B9_7F4A_7C15)
                .wrapping_add(
                    u64::try_from(attempt)
                        .unwrap_or(0)
                        .wrapping_mul(0x517C_C1B7_2722_0A95),
                );
            let mut rng = StreamRng::derive(self.seed, label, salt);
            let Some(template) = Self::pick_campaign_template(&mut rng, templates, excluded_kinds)
            else {
                return false;
            };
            excluded_kinds.insert(template.kind.clone());
            if self
                .create_campaign_from_template(
                    &template,
                    start_at_ms,
                    now_ms,
                    excluded_skus,
                    max_promos,
                    index,
                )
                .is_some()
            {
                return true;
            }
        }
        false
    }

    /// Ensures a hero campaign is live for an active boom; returns its id.
    pub fn ensure_campaign_for_boom(&mut self, boom_kind: &str, now_ms: i64) -> Option<String> {
        let mut index = CampaignLeftIndex::new(self);
        self.ensure_campaign_for_boom_with_index(boom_kind, now_ms, &mut index)
    }

    #[allow(clippy::too_many_lines)]
    fn ensure_campaign_for_boom_with_index(
        &mut self,
        boom_kind: &str,
        now_ms: i64,
        index: &mut CampaignLeftIndex,
    ) -> Option<String> {
        if self.world_events.content.promo_campaigns.is_empty() {
            return None;
        }
        if let Some(campaign) = self.vault.promo_campaigns.iter().find(|campaign| {
            campaign.boom_kinds.iter().any(|kind| kind == boom_kind)
                && campaign_state_with_left(campaign, now_ms, index.left(&campaign.id)) == "active"
        }) {
            return Some(campaign.id.clone());
        }
        if let Some(upcoming) = self
            .vault
            .promo_campaigns
            .iter()
            .find(|campaign| {
                campaign.boom_kinds.iter().any(|kind| kind == boom_kind)
                    && campaign_state_with_left(campaign, now_ms, index.left(&campaign.id))
                        == "upcoming"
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
                }
            }
            self.activate_scheduled_campaign_promos(now_ms, index);
            return Some(upcoming.id);
        }
        let templates = self.vault_promo_templates();
        let template = templates
            .iter()
            .find(|template| template.boom_kinds.iter().any(|kind| kind == boom_kind))
            .cloned()?;
        let active_boom_kinds: BTreeSet<String> = self
            .world_events
            .active_booms
            .iter()
            .filter(|boom| boom.is_active_at(now_ms))
            .map(|boom| boom.kind.clone())
            .collect();
        let max_hero = usize::from(self.rules.promos.max_hero_campaigns.max(1));
        let max_concurrent = usize::from(self.rules.promos.max_concurrent.max(1));
        let min_featured = usize::try_from(
            self.rules
                .promos
                .featured_skus_range
                .first()
                .copied()
                .unwrap_or(4),
        )
        .unwrap_or(4)
        .max(1);
        let active: Vec<(String, i64, Vec<String>)> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| {
                campaign_state_with_left(campaign, now_ms, index.left(&campaign.id)) == "active"
            })
            .map(|campaign| {
                (
                    campaign.id.clone(),
                    campaign.ends_at_ms,
                    campaign.boom_kinds.clone(),
                )
            })
            .collect();
        let live_promos_by_campaign = {
            let mut counts: BTreeMap<String, usize> = BTreeMap::new();
            for promo in &self.vault.promos {
                if promo.end_at_ms <= now_ms
                    || promo.remaining() == 0
                    || !self.is_sku_promo_eligible(&promo.sku)
                {
                    continue;
                }
                if let Some(campaign_id) = promo.campaign_id.as_deref() {
                    *counts.entry(campaign_id.to_string()).or_default() += 1;
                }
            }
            counts
        };
        let mut evictable: Vec<(String, i64)> = active
            .iter()
            .filter(|(_, _, boom_kinds)| {
                !boom_kinds
                    .iter()
                    .any(|kind| active_boom_kinds.contains(kind))
            })
            .map(|(id, ends, _)| (id.clone(), *ends))
            .collect();
        evictable.sort_by(|a, b| a.1.cmp(&b.1).then_with(|| a.0.cmp(&b.0)));
        let mut projected_active = active.len();
        let mut projected_live_promos = self.vault_live_promo_count(now_ms);
        let mut victims: Vec<String> = Vec::new();
        for (campaign_id, _) in evictable {
            if projected_active < max_hero
                && projected_live_promos.saturating_add(min_featured) <= max_concurrent
            {
                break;
            }
            projected_active = projected_active.saturating_sub(1);
            projected_live_promos = projected_live_promos.saturating_sub(
                live_promos_by_campaign
                    .get(&campaign_id)
                    .copied()
                    .unwrap_or(0),
            );
            victims.push(campaign_id);
        }
        if projected_active >= max_hero
            || projected_live_promos.saturating_add(min_featured) > max_concurrent
        {
            return None;
        }
        let backup = (!victims.is_empty()).then(|| self.clone());
        for victim in &victims {
            self.end_campaign_early(victim, now_ms);
        }
        let mut excluded_skus = BTreeSet::new();
        for campaign in &self.vault.promo_campaigns {
            if campaign_state_with_left(campaign, now_ms, index.left(&campaign.id)) != "ended" {
                for sku in &campaign.featured_skus {
                    excluded_skus.insert(sku.clone());
                }
            }
        }
        let created = self.create_campaign_from_template(
            &template,
            now_ms,
            now_ms,
            &excluded_skus,
            usize::MAX,
            index,
        );
        if created.is_none()
            && let Some(backup) = backup
        {
            *self = backup;
        }
        created
    }

    /// Deterministic campaign maintenance: marks exhausted campaigns ended,
    /// activates scheduled promos naturally, maintains 4–6 active hero
    /// campaigns, boom tie-ins and one upcoming campaign within the global
    /// `max_concurrent` promo cap. Pure and safe to call on hydration/ticks.
    #[allow(clippy::too_many_lines)]
    pub fn ensure_vault_campaigns(&mut self) {
        let now = self.world_time_ms;
        let mut index = CampaignLeftIndex::new(self);
        let exhausted: Vec<String> = self
            .vault
            .promo_campaigns
            .iter()
            .filter(|campaign| campaign.window_active(now))
            .filter(|campaign| index.left(&campaign.id) == 0)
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
        self.activate_scheduled_campaign_promos(now, &index);
        if !self.seed_only {
            self.cancel_overpriced_bot_quotes_for_promos(now);
        }
        if self.world_events.content.promo_campaigns.is_empty() {
            return;
        }
        let active_boom_kinds: Vec<String> = self
            .world_events
            .active_booms
            .iter()
            .filter(|boom| boom.is_active_at(now))
            .map(|boom| boom.kind.clone())
            .collect();
        for boom_kind in active_boom_kinds {
            let _ = self.ensure_campaign_for_boom_with_index(&boom_kind, now, &mut index);
        }
        let max_concurrent = usize::from(self.rules.promos.max_concurrent.max(1));
        let hero_min = usize::from(self.rules.promos.hero_min_active.max(1));
        let hero_target = usize::from(
            self.rules
                .promos
                .hero_target_active
                .max(self.rules.promos.hero_min_active)
                .min(self.rules.promos.max_hero_campaigns.max(1)),
        );
        let target = hero_target.max(hero_min);
        let min_featured = usize::try_from(
            self.rules
                .promos
                .featured_skus_range
                .first()
                .copied()
                .unwrap_or(4),
        )
        .unwrap_or(4)
        .max(1);
        let mut templates: Option<Vec<crate::world_events::content::PromoCampaignTemplate>> = None;
        loop {
            let active = self
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| {
                    campaign_state_with_left(campaign, now, index.left(&campaign.id)) == "active"
                })
                .count();
            let live_promos = self.vault_live_promo_count(now);
            if active >= target || live_promos >= max_concurrent {
                break;
            }
            let available_slots = max_concurrent.saturating_sub(live_promos);
            let needed_after = hero_min.saturating_sub(active.saturating_add(1));
            let reserved = needed_after.saturating_mul(min_featured);
            let max_promos_this = available_slots.saturating_sub(reserved);
            if max_promos_this < min_featured {
                break;
            }
            let mut excluded = self.active_campaign_kinds(now, &index);
            let excluded_skus: BTreeSet<String> = self
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| {
                    campaign_state_with_left(campaign, now, index.left(&campaign.id)) != "ended"
                })
                .flat_map(|campaign| campaign.featured_skus.iter().cloned())
                .collect();
            if templates.is_none() {
                templates = Some(self.vault_promo_templates());
            }
            let templates_ref = templates.as_deref().unwrap_or(&[]);
            if !self.try_create_campaign_with_templates(
                templates_ref,
                &mut excluded,
                now,
                now,
                &excluded_skus,
                max_promos_this,
                &mut index,
            ) {
                break;
            }
        }
        let desired_upcoming = usize::from(self.rules.promos.upcoming_campaigns.min(2));
        if desired_upcoming > 0 {
            loop {
                let upcoming = self
                    .vault
                    .promo_campaigns
                    .iter()
                    .filter(|campaign| {
                        campaign_state_with_left(campaign, now, index.left(&campaign.id))
                            == "upcoming"
                    })
                    .count();
                if upcoming >= desired_upcoming
                    || self.vault_live_promo_count(now) >= max_concurrent
                {
                    break;
                }
                let active_end = self
                    .vault
                    .promo_campaigns
                    .iter()
                    .filter(|campaign| {
                        campaign_state_with_left(campaign, now, index.left(&campaign.id))
                            == "active"
                    })
                    .map(|campaign| campaign.ends_at_ms)
                    .min();
                let Some(start_at) = active_end else {
                    break;
                };
                let mut excluded = self.active_campaign_kinds(now, &index);
                for campaign in &self.vault.promo_campaigns {
                    if campaign_state_with_left(campaign, now, index.left(&campaign.id))
                        == "upcoming"
                    {
                        excluded.insert(campaign.kind.clone());
                    }
                }
                let excluded_skus: BTreeSet<String> = self
                    .vault
                    .promo_campaigns
                    .iter()
                    .filter(|campaign| {
                        campaign_state_with_left(campaign, now, index.left(&campaign.id)) != "ended"
                    })
                    .flat_map(|campaign| campaign.featured_skus.iter().cloned())
                    .collect();
                if templates.is_none() {
                    templates = Some(self.vault_promo_templates());
                }
                let templates_ref = templates.as_deref().unwrap_or(&[]);
                if !self.try_create_campaign_with_templates(
                    templates_ref,
                    &mut excluded,
                    start_at.max(now),
                    now,
                    &excluded_skus,
                    usize::MAX,
                    &mut index,
                ) {
                    break;
                }
            }
        }
        let max_hero = usize::from(self.rules.promos.max_hero_campaigns.max(1));
        loop {
            let active: Vec<(String, i64, Vec<String>)> = self
                .vault
                .promo_campaigns
                .iter()
                .filter(|campaign| {
                    campaign_state_with_left(campaign, now, index.left(&campaign.id)) == "active"
                })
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
                .filter(|boom| boom.is_active_at(now))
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
        self.prune_campaign_records(&mut index);
    }

    /// Cancels bot buy orders and wanted ads priced above the current
    /// promo-aware cap for every promo-affected SKU. Idempotent and
    /// revision-free; side effects from legacy hydration defer to this tick.
    fn cancel_overpriced_bot_quotes_for_promos(&mut self, now_ms: i64) {
        let active_discounts = self.active_promo_discount_index_at(now_ms);
        let affected = self.promo_affected_skus(now_ms);
        if affected.is_empty() {
            return;
        }
        let baseline_context = crate::valuation::dynamics::DerivedBaselineContext::for_world(self);
        let mut caps = BTreeMap::new();
        for sku in affected {
            let (reference_cents, fvm) =
                match self.campaign_reference_and_fvm_fast(&baseline_context, &sku) {
                    Ok((reference, fvm)) => (Some(reference.max(1)), fvm.max(1)),
                    Err(_) => (None, self.sku_fvm_cents(&sku).max(1)),
                };
            let reference = reference_cents.unwrap_or(1);
            // Wanted collectors may bid up to ~116-120% of FVM; using the
            // highest channel desired value keeps the sweep from cancelling
            // ads the channel helper itself would allow during cooling.
            let desired = reference.max(crate::valuation::mul_div_sat(fvm, 12_000, 10_000));
            let cap = PromoBuyCap::for_sku_with_active_discount_and_reference(
                self,
                &sku,
                now_ms,
                active_discounts.discount_bps(&sku),
                reference_cents,
            )
            .apply(desired)
            .max(1);
            caps.insert(sku, cap);
        }
        if caps.is_empty() {
            return;
        }
        self.cancel_bot_wanted_ads_above_caps(&caps, now_ms);
        self.cancel_bot_buy_orders_above_caps(&caps, now_ms);
        for sku in caps.keys() {
            self.market_maker_on_promo_change(sku, now_ms);
        }
    }
}
