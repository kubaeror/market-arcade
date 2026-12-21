//! Deterministic category/collection booms: scheduling, gradual multi-hour
//! meta/reference/FVM climb, bot FOMO helpers, promo tie-ins, supply waves and
//! natural unwind/correction events.

use std::collections::BTreeSet;

use domain::rng::{StreamRng, splitmix64};
use serde::{Deserialize, Serialize};

use super::content::BoomEventTemplate;
use super::director::flash_weight_for_regime;
use super::news::ArticleDraft;
use super::state::{
    BOOM_GROWTH_PHASE_BPS, BoomRecord, BoomRuntime, EventEffects, MAX_WORLD_EVENTS, WorldEvent,
};
use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::vault::state::HOUSE_RETAIL_ACTOR;
use crate::world::World;

/// Maximum retained boom history records.
pub const MAX_BOOM_HISTORY: usize = 64;
/// Maximum targets shocked per boom tick (bound on tick work).
const MAX_BOOM_TARGETS: usize = 24;

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn roll_range(rng: &mut StreamRng, lo: u64, hi: u64) -> u64 {
    if hi <= lo {
        return lo;
    }
    let span = i64::try_from(hi.saturating_sub(lo).saturating_add(1)).unwrap_or(i64::MAX);
    lo.saturating_add(u64::try_from(rng.range_i64(0, span.max(1))).unwrap_or(0))
}

/// Public boom view for `/api/world/status`, `/api/vault/campaigns` and shells.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct BoomView {
    /// Boom id.
    pub id: String,
    /// Template id.
    pub template_id: String,
    /// Boom kind.
    pub kind: String,
    /// Display title.
    pub title: String,
    /// Description.
    pub description: String,
    /// `category` or `collection`.
    pub target_mode: String,
    /// Categories.
    pub categories: Vec<String>,
    /// Collections.
    pub collections: Vec<String>,
    /// Target SKUs.
    pub targets: Vec<String>,
    /// `rise` or `unwind` phase.
    pub phase: String,
    /// Start time.
    pub started_at_ms: i64,
    /// End time.
    pub ends_at_ms: i64,
    /// Countdown in ms.
    pub countdown_ms: i64,
    /// Progress in bps.
    pub progress_bps: i64,
    /// Target reference/FVM move in bps.
    pub reference_rise_bps: i64,
    /// Target demand/meta move in bps.
    pub demand_rise_bps: i64,
    /// Applied reference move in bps.
    pub reference_applied_bps: i64,
    /// Applied demand move in bps.
    pub demand_applied_bps: i64,
    /// Attention score in bps.
    pub attention_bps: i64,
    /// Supply wave units target.
    pub supply_wave_qty: u64,
    /// Supply wave units injected.
    pub supply_injected_qty: u64,
    /// Linked promo campaign id.
    pub promo_campaign_id: Option<String>,
    /// True for bust/correction state.
    pub is_bust: bool,
    /// Whether currently active.
    pub active: bool,
}

/// Deterministic shape: rises to 100% through the growth phase then unwinds
/// 70% of the move during the final 40% so prices cool without staying inflated.
fn shaped_total(total_bps: i64, progress_bps: i64, is_bust: bool) -> i64 {
    let progress = progress_bps.clamp(0, 10_000);
    if progress <= BOOM_GROWTH_PHASE_BPS {
        crate::valuation::mul_div_sat(total_bps, progress, BOOM_GROWTH_PHASE_BPS)
    } else {
        let unwind_span = 10_000i64.saturating_sub(BOOM_GROWTH_PHASE_BPS).max(1);
        let unwind_progress = (progress - BOOM_GROWTH_PHASE_BPS).clamp(0, unwind_span);
        // Booms fully unwind the scheduled reference/meta target so repeated
        // booms do not inflate anchors; busts retain a 40% net correction.
        let unwind_share = if is_bust { 6_000 } else { 10_000 };
        let unwind_total = crate::valuation::mul_div_sat(total_bps, unwind_share, 10_000);
        let unwound = crate::valuation::mul_div_sat(unwind_total, unwind_progress, unwind_span);
        total_bps.saturating_sub(unwound)
    }
}

impl World {
    fn boom_templates(&self) -> Vec<BoomEventTemplate> {
        self.world_events.content.boom_events.clone()
    }

    /// Active boom views at the current world time.
    #[must_use]
    pub fn active_boom_views(&self) -> Vec<BoomView> {
        let now = self.world_time_ms;
        let mut views: Vec<BoomView> = self
            .world_events
            .active_booms
            .iter()
            .filter(|boom| now >= boom.started_at_ms && now < boom.ends_at_ms)
            .map(|boom| {
                let progress = boom.progress_bps(now);
                BoomView {
                    id: boom.id.clone(),
                    template_id: boom.template_id.clone(),
                    kind: boom.kind.clone(),
                    title: boom.title.clone(),
                    description: boom.description.clone(),
                    target_mode: boom.target_mode.clone(),
                    categories: boom.categories.clone(),
                    collections: boom.collections.clone(),
                    targets: boom.targets.clone(),
                    phase: if progress < BOOM_GROWTH_PHASE_BPS {
                        "rise".to_string()
                    } else {
                        "unwind".to_string()
                    },
                    started_at_ms: boom.started_at_ms,
                    ends_at_ms: boom.ends_at_ms,
                    countdown_ms: boom.remaining_ms(now),
                    progress_bps: progress,
                    reference_rise_bps: boom.reference_rise_bps,
                    demand_rise_bps: boom.demand_rise_bps,
                    reference_applied_bps: boom.posted_reference_bps,
                    demand_applied_bps: boom.posted_demand_bps,
                    attention_bps: boom.attention_bps,
                    supply_wave_qty: boom.supply_wave_qty,
                    supply_injected_qty: boom.supply_injected_qty,
                    promo_campaign_id: boom.promo_campaign_id.clone(),
                    is_bust: boom.is_bust,
                    active: true,
                }
            })
            .collect();
        views.sort_by(|a, b| a.id.cmp(&b.id));
        views
    }

    /// Active boom kinds at the current world time.
    #[must_use]
    pub fn active_boom_kinds(&self) -> Vec<String> {
        let kinds: BTreeSet<String> = self
            .active_boom_views()
            .into_iter()
            .map(|view| view.kind)
            .collect();
        kinds.into_iter().collect()
    }

    /// Finds an active boom affecting `sku` (by target or category/collection).
    #[must_use]
    pub fn active_boom_for_sku(&self, sku: &str) -> Option<&BoomRuntime> {
        let now = self.world_time_ms;
        let meta = self.catalog.sku(sku);
        self.world_events.active_booms.iter().find(|boom| {
            if now < boom.started_at_ms || now >= boom.ends_at_ms {
                return false;
            }
            if boom.targets.iter().any(|target| target == sku) {
                return true;
            }
            meta.is_some_and(|meta| {
                boom.categories.iter().any(|c| c == &meta.category)
                    || meta
                        .collection
                        .as_ref()
                        .is_some_and(|collection| boom.collections.contains(collection))
            })
        })
    }

    /// Bot FOMO/momentum bias in bps for a SKU: positive during boom growth,
    /// negative during unwind or bust growth, zero otherwise.
    #[must_use]
    pub fn boom_fomo_bps_for_sku(&self, sku: &str) -> i64 {
        let now = self.world_time_ms;
        let mut best = 0i64;
        for boom in &self.world_events.active_booms {
            if now < boom.started_at_ms || now >= boom.ends_at_ms {
                continue;
            }
            let applies = boom.targets.iter().any(|target| target == sku)
                || self.catalog.sku(sku).is_some_and(|meta| {
                    boom.categories.iter().any(|c| c == &meta.category)
                        || meta
                            .collection
                            .as_ref()
                            .is_some_and(|collection| boom.collections.contains(collection))
                });
            if !applies {
                continue;
            }
            let progress = boom.progress_bps(now);
            let magn = (boom.attention_bps / 3).clamp(500, 1_800);
            let signed = if progress < BOOM_GROWTH_PHASE_BPS {
                if boom.is_bust { -magn } else { magn }
            } else if boom.is_bust {
                magn / 3
            } else {
                -magn
            };
            if signed.abs() > best.abs() {
                best = signed;
            }
        }
        best
    }

    /// Whether a container-sku/target is in an active opening/container boom.
    #[must_use]
    pub fn boom_opening_frenzy_for(&self, sku: &str) -> bool {
        let now = self.world_time_ms;
        self.world_events.active_booms.iter().any(|boom| {
            !boom.is_bust
                && now >= boom.started_at_ms
                && now < boom.ends_at_ms
                && boom.progress_bps(now) < BOOM_GROWTH_PHASE_BPS
                && (boom.targets.iter().any(|target| target == sku)
                    || self
                        .catalog
                        .sku(sku)
                        .is_some_and(|meta| boom.categories.iter().any(|c| c == &meta.category)))
        })
    }

    fn boom_targets_reference_avg(&self, targets: &[String]) -> i64 {
        if targets.is_empty() {
            return 0;
        }
        let mut sum = 0i64;
        let mut count = 0i64;
        for sku in targets {
            if let Some(state) = self.market.state_or_seed(sku) {
                sum = sum.saturating_add(state.reference_price_cents.max(1));
                count += 1;
            }
        }
        if count == 0 { 0 } else { sum / count }
    }

    fn active_boom_count(&self, now_ms: i64) -> usize {
        self.world_events
            .active_booms
            .iter()
            .filter(|boom| now_ms >= boom.started_at_ms && now_ms < boom.ends_at_ms)
            .count()
    }

    fn boom_template_cooldown_ok(&self, template_id: &str, now_ms: i64) -> bool {
        self.world_events
            .boom_cooldowns
            .get(template_id)
            .is_none_or(|until| now_ms >= *until)
    }

    fn boom_template_available(&self, template: &BoomEventTemplate, now_ms: i64) -> bool {
        if template.is_bust {
            return false;
        }
        self.boom_template_cooldown_ok(&template.id, now_ms)
            && !self.world_events.active_booms.iter().any(|boom| {
                boom.kind == template.kind
                    && now_ms >= boom.started_at_ms
                    && now_ms < boom.ends_at_ms
            })
    }

    fn pick_boom_template(
        &self,
        rng: &mut StreamRng,
        core_only: bool,
        now_ms: i64,
    ) -> Option<BoomEventTemplate> {
        let regime = self.sim_regime_label();
        let mut candidates: Vec<(BoomEventTemplate, i64)> = self
            .boom_templates()
            .into_iter()
            .filter(|template| template.weight_bps > 0 && template.reference_rise_bps > 0)
            .filter(|template| self.boom_template_available(template, now_ms))
            .map(|template| {
                let weight = flash_weight_for_regime(
                    &super::content::FlashEventTemplate {
                        id: template.id.clone(),
                        kind: template.kind.clone(),
                        name: template.name.clone(),
                        description: template.description.clone(),
                        duration_range_ms: template.duration_range_ms.clone(),
                        cooldown_ms: template.cooldown_ms,
                        weight_bps: template.weight_bps,
                        favored_regimes: template.favored_regimes.clone(),
                        channels: template.channels.clone(),
                        params: serde_json::Value::Null,
                    },
                    &regime,
                )
                .max(1);
                (template, weight)
            })
            .collect();
        if core_only {
            let core: Vec<(BoomEventTemplate, i64)> = candidates
                .iter()
                .filter(|(template, _)| {
                    matches!(
                        template.kind.as_str(),
                        "sticker_boom" | "capsule_boom" | "case_opening_frenzy"
                    )
                })
                .cloned()
                .collect();
            if !core.is_empty() {
                candidates = core;
            }
        }
        if candidates.is_empty() {
            return None;
        }
        let total: i64 = candidates
            .iter()
            .map(|(_, weight)| *weight)
            .fold(0i64, i64::saturating_add)
            .max(1);
        let mut roll = rng.range_i64(0, total);
        for (template, weight) in candidates {
            roll -= weight.max(1);
            if roll < 0 {
                return Some(template);
            }
        }
        None
    }

    /// Bootstraps the boom scheduler on load/hydration. Existing production
    /// worlds start a deterministic Sticker Boom immediately if no boom is
    /// active or past-due.
    pub fn ensure_boom_bootstrap(&mut self) {
        if self.world_events.boom_bootstrapped {
            return;
        }
        self.world_events.boom_bootstrapped = true;
        if !self.rules.booms.enabled {
            return;
        }
        let now = self.world_time_ms;
        let has_history = !self.world_events.boom_history.is_empty();
        let has_active = self.active_boom_count(now) > 0;
        let never_started = self.world_events.last_boom_started_ms.is_none()
            && self.world_events.next_boom_due_ms.is_none();
        let due = never_started && !has_history && !has_active;
        if due {
            let delay = i64::try_from(self.rules.booms.first_boom_delay_ms).unwrap_or(0);
            let due_at = now.saturating_add(delay.max(0));
            if due_at > now {
                self.world_events.next_boom_due_ms = Some(due_at);
                return;
            }
            let templates = self.boom_templates();
            let first = templates
                .iter()
                .find(|template| !template.is_bust && template.kind == "sticker_boom")
                .or_else(|| {
                    templates
                        .iter()
                        .find(|template| !template.is_bust && template.kind == "capsule_boom")
                })
                .or_else(|| templates.iter().find(|template| !template.is_bust))
                .cloned();
            if let Some(template) = first {
                let _ = self.start_boom_template(&template, "schedule", now);
            }
        }
    }

    /// Public manual/test trigger for a boom template id or kind.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::EventNotFound`] when no boom template matches.
    pub fn trigger_boom_template(
        &mut self,
        template_id_or_kind: &str,
        source: &str,
        now_ms: i64,
    ) -> Result<WorldEvent, WorldError> {
        let template = self
            .world_events
            .content
            .boom_event(template_id_or_kind)
            .cloned()
            .or_else(|| {
                self.world_events
                    .content
                    .boom_by_kind(template_id_or_kind)
                    .cloned()
            })
            .ok_or_else(|| WorldError::EventNotFound(template_id_or_kind.to_string()))?;
        self.start_boom_template(&template, source, now_ms)
            .ok_or_else(|| WorldError::EventNotFound(template_id_or_kind.to_string()))
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn start_boom_template(
        &mut self,
        template: &BoomEventTemplate,
        source: &str,
        now_ms: i64,
    ) -> Option<WorldEvent> {
        let serial = self.world_events.next_boom_serial;
        self.world_events.next_boom_serial = serial.saturating_add(1);
        let boom_id = format!("boom_{serial:06}");
        let mut rng = StreamRng::derive(self.seed, "world_boom_duration", serial);
        let t_lo = u64::try_from(
            template
                .duration_range_ms
                .first()
                .copied()
                .unwrap_or(43_200_000)
                .max(1),
        )
        .unwrap_or(43_200_000);
        let t_hi = u64::try_from(
            template
                .duration_range_ms
                .get(1)
                .copied()
                .unwrap_or(129_600_000)
                .max(i64::try_from(t_lo).unwrap_or(43_200_000)),
        )
        .unwrap_or(129_600_000);
        let c_lo = self
            .rules
            .booms
            .duration_range_ms
            .first()
            .copied()
            .unwrap_or(43_200_000);
        let c_hi = self
            .rules
            .booms
            .duration_range_ms
            .get(1)
            .copied()
            .unwrap_or(129_600_000);
        let dur_lo = t_lo.max(c_lo).min(t_hi);
        let dur_hi = t_hi.min(c_hi).max(dur_lo);
        let duration_ms = i64::try_from(roll_range(&mut rng, dur_lo, dur_hi)).unwrap_or(43_200_000);
        let ends_at_ms = now_ms.saturating_add(duration_ms.max(self.rules.tick_ms.max(1)));
        // Choose collection for collection targets.
        let mut target_rng = StreamRng::derive(self.seed, "world_boom_targets", serial);
        let chosen_collection = if template.target_mode == "collection" {
            let mut collections: BTreeSet<String> = BTreeSet::new();
            if template.collections.is_empty() {
                for meta in self.catalog.skus.values() {
                    if (template.categories.is_empty()
                        || template.categories.iter().any(|c| c == &meta.category))
                        && let Some(collection) = &meta.collection
                    {
                        collections.insert(collection.clone());
                    }
                }
            } else {
                for collection in &template.collections {
                    collections.insert(collection.clone());
                }
            }
            let mut list: Vec<String> = collections.into_iter().collect();
            if list.is_empty() {
                None
            } else {
                target_rng.shuffle(&mut list);
                list.first().cloned()
            }
        } else if !template.collections.is_empty() {
            template.collections.first().cloned()
        } else {
            None
        };
        let collections: Vec<String> = if template.target_mode == "collection" {
            chosen_collection.into_iter().collect()
        } else {
            template.collections.clone()
        };
        let mut candidates: Vec<String> = self
            .catalog
            .skus
            .iter()
            .filter(|(_, meta)| {
                (template.categories.is_empty()
                    || template.categories.iter().any(|c| c == &meta.category))
                    && (collections.is_empty()
                        || meta
                            .collection
                            .as_ref()
                            .is_some_and(|c| collections.contains(c)))
            })
            .map(|(sku, _)| sku.clone())
            .collect();
        if candidates.is_empty() {
            return None;
        }
        target_rng.shuffle(&mut candidates);
        candidates.truncate(MAX_BOOM_TARGETS);
        candidates.sort();
        let targets = candidates;
        // Tie-in hero campaign (force live while boom is active).
        let mut promo_campaign_id = None;
        for campaign_id in &template.promo_campaign_kinds {
            let campaign_template = self
                .world_events
                .content
                .promo_campaign(campaign_id)
                .or_else(|| {
                    self.world_events
                        .content
                        .promo_campaigns
                        .iter()
                        .find(|candidate| candidate.kind == *campaign_id)
                })
                .cloned();
            if let Some(campaign_template) = campaign_template
                && let Some(id) = self.ensure_campaign_for_boom(&template.kind, now_ms)
            {
                let _ = campaign_template;
                promo_campaign_id = Some(id);
                break;
            }
        }
        let mut effects = EventEffects {
            attention_bps: template.attention_bps.max(0),
            demand_bps: template.demand_rise_bps,
            reference_shock_bps: 0,
            ..EventEffects::default()
        };
        effects
            .flags
            .push(if template.is_bust { "bust" } else { "boom" }.to_string());
        effects.flags.push(template.kind.clone());
        effects.extra_ints.insert(
            "reference_rise_bps".to_string(),
            template.reference_rise_bps,
        );
        effects
            .extra_ints
            .insert("demand_rise_bps".to_string(), template.demand_rise_bps);
        effects.extra_ints.insert(
            "target_count".to_string(),
            i64::try_from(targets.len()).unwrap_or(0),
        );
        if let Some(campaign_id) = &promo_campaign_id {
            for promo in &self.vault.promos {
                if promo.campaign_id.as_deref() == Some(campaign_id.as_str()) {
                    effects.promo_ids.push(promo.id.clone());
                }
            }
        }
        let event_serial = self.world_events.next_event_serial;
        self.world_events.next_event_serial = event_serial.saturating_add(1);
        let event_id = format!("wevt_{event_serial:06}");
        let event = WorldEvent {
            id: event_id.clone(),
            template_id: template.id.clone(),
            kind: template.kind.clone(),
            name: template.name.clone(),
            description: template.description.clone(),
            tier: "boom".to_string(),
            source: source.to_string(),
            start_at_ms: now_ms,
            end_at_ms: ends_at_ms,
            announced_at_ms: now_ms,
            params: serde_json::Value::Null,
            targets: targets.clone(),
            categories: template.categories.clone(),
            summary: template.description.clone(),
            headline: template.name.clone(),
            effects,
            news_id: None,
            finalized: false,
            boom_id: Some(boom_id.clone()),
        };
        self.world_events.events.push(event.clone());
        if self.world_events.events.len() > MAX_WORLD_EVENTS {
            let overflow = self.world_events.events.len() - MAX_WORLD_EVENTS;
            self.world_events.events.drain(0..overflow);
        }
        let entry_reference_cents = self.boom_targets_reference_avg(&targets);
        let runtime = BoomRuntime {
            id: boom_id.clone(),
            template_id: template.id.clone(),
            kind: template.kind.clone(),
            title: template.name.clone(),
            description: template.description.clone(),
            event_id: event_id.clone(),
            target_mode: template.target_mode.clone(),
            categories: template.categories.clone(),
            collections,
            targets: targets.clone(),
            started_at_ms: now_ms,
            ends_at_ms,
            reference_rise_bps: template.reference_rise_bps,
            demand_rise_bps: template.demand_rise_bps,
            attention_bps: template.attention_bps,
            entry_reference_cents,
            posted_reference_bps: 0,
            posted_demand_bps: 0,
            posted_attention_bps: 0,
            supply_wave_qty: template.supply_wave_qty,
            supply_injected_qty: 0,
            promo_campaign_id,
            is_bust: template.is_bust,
            phase: "rise".to_string(),
            last_update_tick: None,
        };
        self.world_events.active_booms.push(runtime);
        let cooldown_until = now_ms.saturating_add(template.cooldown_ms.max(0));
        self.world_events
            .boom_cooldowns
            .insert(template.id.clone(), cooldown_until);
        self.world_events
            .cooldowns
            .insert(template.id.clone(), cooldown_until);
        self.world_events.last_boom_started_ms = Some(now_ms);
        let cadence = i64::try_from(self.rules.booms.cadence_ms)
            .unwrap_or(21_600_000)
            .max(1);
        self.world_events.next_boom_due_ms = Some(now_ms.saturating_add(cadence));
        // Event article (revision bumped here; hydration restores revision).
        let _ = self.publish_event_article(&event, now_ms);
        if let Some(first) = targets.first()
            && template.attention_bps > 0
        {
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(first.clone()),
                score_bps: template.attention_bps.clamp(0, 10_000),
                reason: format!("boom_{}", template.kind),
                related_id: Some(boom_id),
            });
        }
        let trigger = self.new_bot_trigger(
            "category_boom",
            Some(event_id),
            now_ms,
            serde_json::json!({
                "kind": template.kind,
                "targets": targets,
                "categories": template.categories,
                "is_bust": template.is_bust,
            }),
        );
        self.world_events.pending_bot_triggers.push(trigger);
        self.recompute_macro_state(now_ms);
        self.sync_active_event_kinds(now_ms);
        self.world_events
            .active_event(&event.id)
            .cloned()
            .or(Some(event))
    }

    fn boom_meta_keys(&self, boom: &BoomRuntime) -> Vec<String> {
        let mut keys: BTreeSet<String> = BTreeSet::new();
        for category in &boom.categories {
            keys.insert(Self::meta_category_key(category));
        }
        for collection in &boom.collections {
            keys.insert(Self::meta_collection_key(collection));
        }
        for sku in &boom.targets {
            for key in self.vault_meta_keys_for_sku(sku) {
                keys.insert(key);
            }
        }
        keys.into_iter().collect()
    }

    fn inject_boom_supply_wave(&mut self, boom: &mut BoomRuntime, now_ms: i64) {
        let remaining = boom
            .supply_wave_qty
            .saturating_sub(boom.supply_injected_qty);
        if remaining == 0 || boom.targets.is_empty() {
            return;
        }
        let mut left = remaining;
        let mut injected_total = 0u64;
        let mut targets = boom.targets.clone();
        targets.sort();
        for (index, sku) in targets.iter().enumerate() {
            if left == 0 {
                break;
            }
            let Some(meta) = self.catalog.sku(sku).cloned() else {
                continue;
            };
            let targets_left = u64::try_from(targets.len().saturating_sub(index))
                .unwrap_or(1)
                .max(1);
            let mut share = left.div_ceil(targets_left).max(1).min(left);
            let status = self.vault_category_cap_status(&meta.category);
            let room = status.max_units.saturating_sub(status.units);
            if room == 0 {
                continue;
            }
            share = share.min(room).max(1);
            let seed_price = meta.seed_price_cents.max(1);
            let mut injected = 0u64;
            if meta.stackable {
                let basis = seed_price.saturating_mul(i64::try_from(share).unwrap_or(i64::MAX));
                if self
                    .mint_stack(
                        HOUSE_RETAIL_ACTOR,
                        sku,
                        share,
                        basis,
                        "boom_supply_wave",
                        None,
                        None,
                    )
                    .is_ok()
                {
                    self.vault_adjust_stock(sku, i64::try_from(share).unwrap_or(0));
                    injected = share;
                }
            } else if self
                .mint_instance(
                    HOUSE_RETAIL_ACTOR,
                    sku,
                    meta.min_float_micro.unwrap_or(100_000).clamp(0, 1_000_000),
                    meta.wear.clone(),
                    meta.edition.clone(),
                    seed_price,
                    "boom_supply_wave",
                    None,
                    None,
                )
                .is_ok()
            {
                self.vault_adjust_stock(sku, 1);
                injected = 1;
            }
            if injected > 0 {
                let _ = self.refresh_vault_intake_sku(sku, now_ms);
                let _ = self.refresh_vault_category_state(&meta.category);
                self.emit_mib(MibSignal::SupplyChange {
                    sku: sku.clone(),
                    delta_qty: i64::try_from(injected).unwrap_or(0),
                    source: "boom_supply_wave".to_string(),
                    related_id: Some(boom.id.clone()),
                });
                left = left.saturating_sub(injected);
                injected_total = injected_total.saturating_add(injected);
            }
        }
        boom.supply_injected_qty = boom.supply_injected_qty.saturating_add(injected_total);
    }

    fn apply_boom_step(&mut self, boom: &mut BoomRuntime, now_ms: i64, tick_index: u64) {
        let progress = boom.progress_bps(now_ms);
        if !boom.is_bust && progress >= BOOM_GROWTH_PHASE_BPS && boom.entry_reference_cents > 0 {
            // Unwind booms back to the pre-boom reference average (tape-driven
            // overshoot included) so repeated booms do not inflate anchors.
            let current = self.boom_targets_reference_avg(&boom.targets);
            let delta_bps = if current > 0 {
                crate::valuation::mul_div_sat(
                    boom.entry_reference_cents.saturating_sub(current),
                    10_000,
                    current,
                )
            } else {
                0
            };
            if delta_bps != 0 {
                for sku in &boom.targets {
                    let _ = self.apply_reference_shock(sku, delta_bps.clamp(-500, 500));
                }
            }
            let shaped = shaped_total(boom.reference_rise_bps, progress, boom.is_bust);
            boom.posted_reference_bps = shaped;
        } else {
            let desired_ref = shaped_total(boom.reference_rise_bps, progress, boom.is_bust);
            let delta_ref = desired_ref.saturating_sub(boom.posted_reference_bps);
            if delta_ref != 0 {
                for sku in &boom.targets {
                    let _ = self.apply_reference_shock(sku, delta_ref);
                }
                boom.posted_reference_bps = desired_ref;
            }
        }
        let desired_dem = shaped_total(boom.demand_rise_bps, progress, boom.is_bust);
        let delta_dem = desired_dem.saturating_sub(boom.posted_demand_bps);
        if delta_dem != 0 {
            let keys = self.boom_meta_keys(boom);
            for key in keys {
                self.bump_vault_popularity(&key, delta_dem);
            }
            boom.posted_demand_bps = desired_dem;
        }
        if progress >= BOOM_GROWTH_PHASE_BPS && boom.supply_injected_qty < boom.supply_wave_qty {
            self.inject_boom_supply_wave(boom, now_ms);
        }
        boom.phase = if progress < BOOM_GROWTH_PHASE_BPS {
            "rise".to_string()
        } else {
            "unwind".to_string()
        };
        // Periodic attention/demand signals feed bots/newsroom and meta.
        if tick_index.is_multiple_of(12) && boom.attention_bps > 0 && !boom.targets.is_empty() {
            let idx = usize::try_from(boom.posted_attention_bps / 1_000).unwrap_or(0)
                % boom.targets.len();
            let sku = boom.targets[idx].clone();
            self.emit_mib(MibSignal::AttentionSignal {
                sku: Some(sku),
                score_bps: boom.attention_bps.clamp(500, 6_000),
                reason: format!("boom_{}", boom.kind),
                related_id: Some(boom.id.clone()),
            });
            self.emit_mib(MibSignal::DemandSignal {
                sku: Some(boom.targets.first().cloned().unwrap_or_default()),
                qty: 0,
                gross_cents: 0,
                side: None,
                source: format!("boom_{}", boom.kind),
                strength_bps: (boom.demand_rise_bps / 8).clamp(-1_200, 1_200),
            });
            boom.posted_attention_bps = boom
                .posted_attention_bps
                .saturating_add((boom.attention_bps / 10).max(1));
        }
        boom.last_update_tick = Some(tick_index);
    }

    fn finalize_boom(&mut self, boom: &mut BoomRuntime, now_ms: i64) {
        if !boom.is_bust && boom.entry_reference_cents > 0 {
            let current = self.boom_targets_reference_avg(&boom.targets);
            let delta_bps = if current > 0 {
                crate::valuation::mul_div_sat(
                    boom.entry_reference_cents.saturating_sub(current),
                    10_000,
                    current,
                )
            } else {
                0
            };
            if delta_bps != 0 {
                for sku in &boom.targets {
                    let _ = self.apply_reference_shock(sku, delta_bps.clamp(-500, 500));
                }
            }
            boom.posted_reference_bps = 0;
        } else {
            let desired_ref = shaped_total(boom.reference_rise_bps, 10_000, boom.is_bust);
            let delta_ref = desired_ref.saturating_sub(boom.posted_reference_bps);
            if delta_ref != 0 {
                for sku in &boom.targets {
                    let _ = self.apply_reference_shock(sku, delta_ref);
                }
                boom.posted_reference_bps = desired_ref;
            }
        }
        if boom.supply_injected_qty < boom.supply_wave_qty {
            self.inject_boom_supply_wave(boom, now_ms);
        }
        if let Some(event) = self
            .world_events
            .events
            .iter_mut()
            .find(|event| event.id == boom.event_id)
        {
            event.finalized = true;
            event.summary = format!(
                "{} cooled off after a {} reference swing; supply returned to the books.",
                boom.title,
                super::format_pct_bps(boom.reference_rise_bps)
            );
            event.effects.flags.push("finalized".to_string());
        }
        let record = BoomRecord {
            id: boom.id.clone(),
            template_id: boom.template_id.clone(),
            kind: boom.kind.clone(),
            title: boom.title.clone(),
            started_at_ms: boom.started_at_ms,
            ended_at_ms: now_ms,
            categories: boom.categories.clone(),
            collections: boom.collections.clone(),
            targets: boom.targets.clone(),
            reference_applied_bps: boom.posted_reference_bps,
            demand_applied_bps: boom.posted_demand_bps,
            supply_injected_qty: boom.supply_injected_qty,
            promo_campaign_id: boom.promo_campaign_id.clone(),
            is_bust: boom.is_bust,
        };
        self.world_events.boom_history.push(record);
        if self.world_events.boom_history.len() > MAX_BOOM_HISTORY {
            let overflow = self.world_events.boom_history.len() - MAX_BOOM_HISTORY;
            self.world_events.boom_history.drain(0..overflow);
        }
        let headline = format!("{} ends: supply returns and momentum cools", boom.title);
        let lead = format!(
            "{} finished its scheduled window. Demand and reference prices fade as opened supply and profit-taking hit the book.",
            boom.title
        );
        let _ = self.insert_news_article(
            ArticleDraft {
                category: if boom.is_bust {
                    "updates".to_string()
                } else {
                    "market".to_string()
                },
                channel: "newsroom_headlines".to_string(),
                section: Some("movers".to_string()),
                headline: headline.clone(),
                lead: lead.clone(),
                body: format!(
                    "{lead} Target set {} SKUs and {} units of supply returned during the unwind.",
                    boom.targets.len(),
                    boom.supply_injected_qty
                ),
                author_desk: "desk_market".to_string(),
                related_skus: boom.targets.clone(),
                event_id: Some(boom.event_id.clone()),
                featured_items: boom.targets.iter().take(3).cloned().collect(),
                ..ArticleDraft::default()
            },
            now_ms,
        );
    }

    fn maybe_start_correction(&mut self, record: &BoomRecord, now_ms: i64) {
        if record.is_bust {
            return;
        }
        let chance = self.rules.booms.bust_chance_bps.min(10_000);
        if chance == 0 {
            return;
        }
        let hash = splitmix64(
            self.seed
                ^ fnv1a(record.kind.as_bytes())
                ^ splitmix64(record.started_at_ms.cast_unsigned()),
        ) % 10_000;
        if hash >= chance {
            return;
        }
        let templates = self.boom_templates();
        let mut candidates: Vec<BoomEventTemplate> = templates
            .into_iter()
            .filter(|template| template.is_bust && template.weight_bps > 0)
            .filter(|template| self.boom_template_cooldown_ok(&template.id, now_ms))
            .filter(|template| {
                template.categories.is_empty()
                    || record
                        .categories
                        .iter()
                        .any(|category| template.categories.contains(category))
            })
            .filter(|template| {
                !self.world_events.active_booms.iter().any(|boom| {
                    boom.kind == template.kind
                        && now_ms >= boom.started_at_ms
                        && now_ms < boom.ends_at_ms
                })
            })
            .collect();
        candidates.sort_by_key(|template| template.id.clone());
        let Some(template) = candidates.first().cloned() else {
            return;
        };
        if self.active_boom_count(now_ms) < usize::from(self.rules.booms.max_active.max(1)) {
            let _ = self.start_boom_template(&template, "correction", now_ms);
        }
    }

    /// Runs active boom updates, finalization/aftermath and the deterministic
    /// scheduler. Idempotent per tick index.
    pub fn process_booms_tick(&mut self, now_ms: i64) {
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(now_ms.div_euclid(tick_ms)).unwrap_or(0);
        let runtimes = self.world_events.active_booms.clone();
        let mut kept: Vec<BoomRuntime> = Vec::new();
        let mut finished: Vec<BoomRuntime> = Vec::new();
        for mut boom in runtimes {
            if boom.last_update_tick == Some(tick_index) && now_ms < boom.ends_at_ms {
                kept.push(boom);
                continue;
            }
            if now_ms >= boom.ends_at_ms {
                self.finalize_boom(&mut boom, now_ms);
                finished.push(boom);
            } else {
                self.apply_boom_step(&mut boom, now_ms, tick_index);
                kept.push(boom);
            }
        }
        self.world_events.active_booms = kept;
        for boom in &finished {
            let record = BoomRecord {
                id: boom.id.clone(),
                template_id: boom.template_id.clone(),
                kind: boom.kind.clone(),
                title: boom.title.clone(),
                started_at_ms: boom.started_at_ms,
                ended_at_ms: now_ms,
                categories: boom.categories.clone(),
                collections: boom.collections.clone(),
                targets: boom.targets.clone(),
                reference_applied_bps: boom.posted_reference_bps,
                demand_applied_bps: boom.posted_demand_bps,
                supply_injected_qty: boom.supply_injected_qty,
                promo_campaign_id: boom.promo_campaign_id.clone(),
                is_bust: boom.is_bust,
            };
            self.maybe_start_correction(&record, now_ms);
        }
        if !self.rules.booms.enabled {
            return;
        }
        if !self.world_events.boom_bootstrapped {
            self.ensure_boom_bootstrap();
        }
        let due = self
            .world_events
            .next_boom_due_ms
            .unwrap_or(self.world_time_ms);
        if now_ms < due {
            return;
        }
        let max_active = usize::from(self.rules.booms.max_active.max(1));
        if self.active_boom_count(now_ms) >= max_active {
            return;
        }
        let core_only = self.world_events.next_boom_serial.is_multiple_of(2);
        let mut rng = StreamRng::derive(
            self.seed,
            "world_boom_schedule",
            self.world_events
                .next_boom_serial
                .wrapping_mul(0x9E37_79B9_7F4A_7C15),
        );
        if let Some(template) = self.pick_boom_template(&mut rng, core_only, now_ms) {
            let _ = self.start_boom_template(&template, "schedule", now_ms);
        } else {
            let cadence = i64::try_from(self.rules.booms.cadence_ms).unwrap_or(21_600_000);
            self.world_events.next_boom_due_ms = Some(now_ms.saturating_add(cadence.max(1)));
        }
    }

    /// Available boom templates compatible with the deterministic director.
    pub(super) fn director_boom_candidate(&self, template_id: &str, now_ms: i64) -> Option<i64> {
        let template = self.world_events.content.boom_event(template_id)?;
        if template.weight_bps <= 0 {
            return None;
        }
        if !self.boom_template_cooldown_ok(template_id, now_ms) {
            return None;
        }
        if self.world_events.active_booms.iter().any(|boom| {
            boom.kind == template.kind && now_ms >= boom.started_at_ms && now_ms < boom.ends_at_ms
        }) {
            return None;
        }
        if self.active_boom_count(now_ms) >= usize::from(self.rules.booms.max_active.max(1)) {
            return None;
        }
        let regime = self.sim_regime_label();
        let weight = flash_weight_for_regime(
            &super::content::FlashEventTemplate {
                id: template.id.clone(),
                kind: template.kind.clone(),
                name: template.name.clone(),
                description: template.description.clone(),
                duration_range_ms: template.duration_range_ms.clone(),
                cooldown_ms: template.cooldown_ms,
                weight_bps: template.weight_bps,
                favored_regimes: template.favored_regimes.clone(),
                channels: template.channels.clone(),
                params: serde_json::Value::Null,
            },
            &regime,
        );
        Some(weight.max(1))
    }
}
