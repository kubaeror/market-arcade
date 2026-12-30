//! Boom start: event/runtime creation, promo tie-in, cooldowns and seed mode.

use super::super::StartNotifyScope;
use super::super::content::BoomEventTemplate;
use super::super::state::{BoomRuntime, EventEffects, MAX_WORLD_EVENTS, WorldEvent};
use super::MAX_BOOM_TARGETS;
use crate::error::WorldError;
use crate::mib::MibSignal;
use crate::util::roll_range;
use crate::world::World;
use domain::rng::StreamRng;
use std::collections::BTreeSet;

impl World {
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
        self.start_boom_template_inner(&template, source, now_ms, true)
            .ok_or_else(|| WorldError::EventNotFound(template_id_or_kind.to_string()))
    }

    pub(crate) fn start_boom_template(
        &mut self,
        template: &BoomEventTemplate,
        source: &str,
        now_ms: i64,
    ) -> Option<WorldEvent> {
        self.start_boom_template_inner(template, source, now_ms, true)
    }

    fn boom_target_candidates<'a>(
        &'a self,
        template: &BoomEventTemplate,
        collections: &[String],
    ) -> Vec<&'a str> {
        let index_available =
            !self.catalog.category_skus.is_empty() || !self.catalog.collection_skus.is_empty();
        let mut candidate_pool: Vec<&str> = if index_available {
            let mut pool: Vec<&str> = Vec::new();
            if !template.categories.is_empty() {
                for category in &template.categories {
                    if let Some(skus) = self.catalog.category_skus.get(category) {
                        pool.extend(skus.iter().map(String::as_str));
                    }
                }
            } else if !collections.is_empty() {
                for collection in collections {
                    if let Some(skus) = self.catalog.collection_skus.get(collection) {
                        pool.extend(skus.iter().map(String::as_str));
                    }
                }
            } else {
                pool.extend(self.catalog.skus.keys().map(String::as_str));
            }
            pool
        } else {
            self.catalog.skus.keys().map(String::as_str).collect()
        };
        candidate_pool.sort_unstable();
        candidate_pool.dedup();
        candidate_pool
            .into_iter()
            .filter(|sku| {
                let Some(meta) = self.catalog.skus.get(*sku) else {
                    return false;
                };
                self.is_sku_tradable(sku)
                    && (template.categories.is_empty()
                        || template.categories.iter().any(|c| c == &meta.category))
                    && (collections.is_empty()
                        || meta
                            .collection
                            .as_ref()
                            .is_some_and(|c| collections.contains(c)))
            })
            .collect()
    }

    #[allow(clippy::too_many_arguments, clippy::too_many_lines)]
    pub(super) fn start_boom_template_inner(
        &mut self,
        template: &BoomEventTemplate,
        source: &str,
        now_ms: i64,
        announce: bool,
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
        let mut target_rng = StreamRng::derive(self.seed, "world_boom_targets", serial);
        let chosen_collection = if template.target_mode == "collection" {
            let mut collections: BTreeSet<String> = BTreeSet::new();
            if template.collections.is_empty() {
                if template.categories.is_empty() {
                    collections.extend(self.catalog.collection_skus.keys().cloned());
                } else {
                    for category in &template.categories {
                        if let Some(skus) = self.catalog.category_skus.get(category) {
                            for sku in skus {
                                if let Some(collection) = self
                                    .catalog
                                    .skus
                                    .get(sku)
                                    .and_then(|meta| meta.collection.as_ref())
                                {
                                    collections.insert(collection.clone());
                                }
                            }
                        }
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
        let mut candidates = self.boom_target_candidates(template, &collections);
        if candidates.is_empty() {
            return None;
        }
        // Prefer meaningful, non-dust items when a category has grown large:
        // cheap 25-35 cent stickers make percentage moves noisy from cent
        // rounding, so pick from the upper price band when enough candidates
        // exist (fallback to all candidates for tiny catalogs/collections).
        let priced: Vec<&str> = candidates
            .iter()
            .copied()
            .filter(|sku| {
                self.catalog
                    .sku(sku)
                    .is_some_and(|meta| meta.seed_price_cents >= 100)
            })
            .collect();
        if priced.len() >= MAX_BOOM_TARGETS {
            candidates = priced;
        }
        target_rng.shuffle(&mut candidates);
        candidates.truncate(MAX_BOOM_TARGETS);
        candidates.sort_unstable();
        let targets: Vec<String> = candidates.into_iter().map(str::to_string).collect();
        let promo_campaign_id = if template.promo_campaign_kinds.is_empty() {
            None
        } else {
            self.ensure_campaign_for_boom(&template.kind, now_ms)
        };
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
        self.world_events.prune_start_notified();
        let collection_scoped = template.target_mode == "collection" || !collections.is_empty();
        let entry_reference_cents = self.boom_targets_reference_avg(&targets);
        let entry_target_units: std::collections::BTreeMap<String, u64> = targets
            .iter()
            .map(|sku| {
                let units = u64::try_from((self.vault_target_units_micro(sku) / 1_000_000).max(1))
                    .unwrap_or(1);
                (sku.clone(), units)
            })
            .collect();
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
            entry_target_units,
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
        let cooldown_until = now_ms.saturating_add(self.effective_boom_cooldown_ms(template));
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
        if announce {
            let _ = self.publish_event_article(&event, now_ms);
            self.sync_active_event_kinds(now_ms);
            if !self.seed_only && !matches!(source, "manual" | "test") {
                let _ = self.notify_all_profiles_once(
                    StartNotifyScope::Boom,
                    if template.is_bust {
                        "boom_bust_started"
                    } else {
                        "boom_started"
                    },
                    &boom_id,
                    &format!("{} is live", template.name),
                    &format!(
                        "{} Ends near {}.",
                        template.description,
                        super::super::calendar::format_time_ms(ends_at_ms)
                    ),
                    now_ms,
                );
            }
        } else {
            self.merge_active_event_kinds_seeded(std::slice::from_ref(&template.kind));
        }
        if template.attention_bps > 0 {
            let attention_sku = if collection_scoped {
                None
            } else {
                targets.first().cloned()
            };
            self.emit_mib(MibSignal::AttentionSignal {
                sku: attention_sku,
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
        self.world_events
            .active_event(&event.id)
            .cloned()
            .or(Some(event))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::world::{World, initialize_new_world};
    use std::collections::BTreeSet;

    fn legacy_boom_target_candidates(
        world: &World,
        template: &BoomEventTemplate,
        collections: &[String],
    ) -> Vec<String> {
        let index_available =
            !world.catalog.category_skus.is_empty() || !world.catalog.collection_skus.is_empty();
        let candidate_pool: Vec<&str> = if index_available {
            let mut pool: BTreeSet<&str> = BTreeSet::new();
            if !template.categories.is_empty() {
                for category in &template.categories {
                    if let Some(skus) = world.catalog.category_skus.get(category) {
                        for sku in skus {
                            pool.insert(sku.as_str());
                        }
                    }
                }
            } else if !collections.is_empty() {
                for collection in collections {
                    if let Some(skus) = world.catalog.collection_skus.get(collection) {
                        for sku in skus {
                            pool.insert(sku.as_str());
                        }
                    }
                }
            } else {
                for sku in world.catalog.skus.keys() {
                    pool.insert(sku.as_str());
                }
            }
            pool.into_iter().collect()
        } else {
            world.catalog.skus.keys().map(String::as_str).collect()
        };
        candidate_pool
            .into_iter()
            .filter(|sku| {
                let Some(meta) = world.catalog.skus.get(*sku) else {
                    return false;
                };
                world.is_sku_tradable(sku)
                    && (template.categories.is_empty()
                        || template.categories.iter().any(|c| c == &meta.category))
                    && (collections.is_empty()
                        || meta
                            .collection
                            .as_ref()
                            .is_some_and(|c| collections.contains(c)))
            })
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn borrowed_boom_candidate_pool_matches_legacy_sorted_pool() {
        let (catalog, content) = crate::test_support::load_curated_catalog_and_content();
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, 1_700_006_400_000)
            .expect("world");
        let categories: Vec<String> = world
            .catalog
            .category_skus
            .keys()
            .take(2)
            .cloned()
            .collect();
        assert!(!categories.is_empty());
        let collections: Vec<String> = world
            .catalog
            .collection_skus
            .keys()
            .take(1)
            .cloned()
            .collect();
        let cases: Vec<(BoomEventTemplate, Vec<String>)> = vec![
            (
                BoomEventTemplate {
                    id: "single_category".to_string(),
                    categories: vec![categories[0].clone()],
                    ..BoomEventTemplate::default()
                },
                Vec::new(),
            ),
            (
                BoomEventTemplate {
                    id: "category_union".to_string(),
                    categories: categories.clone(),
                    ..BoomEventTemplate::default()
                },
                Vec::new(),
            ),
            (
                BoomEventTemplate {
                    id: "collection".to_string(),
                    ..BoomEventTemplate::default()
                },
                collections.clone(),
            ),
            (
                BoomEventTemplate {
                    id: "all".to_string(),
                    ..BoomEventTemplate::default()
                },
                Vec::new(),
            ),
        ];
        for (template, collections) in &cases {
            let new_candidates: Vec<String> = world
                .boom_target_candidates(template, collections)
                .into_iter()
                .map(str::to_string)
                .collect();
            let legacy = legacy_boom_target_candidates(&world, template, collections);
            assert_eq!(
                new_candidates, legacy,
                "candidate pool mismatch for template {}",
                template.id
            );
        }
        let mut no_index_catalog = (*world.catalog).clone();
        no_index_catalog.category_skus.clear();
        no_index_catalog.collection_skus.clear();
        world.catalog = std::sync::Arc::new(no_index_catalog);
        assert!(world.catalog.category_skus.is_empty() && world.catalog.collection_skus.is_empty());
        for (template, collections) in &cases {
            let new_candidates: Vec<String> = world
                .boom_target_candidates(template, collections)
                .into_iter()
                .map(str::to_string)
                .collect();
            let legacy = legacy_boom_target_candidates(&world, template, collections);
            assert_eq!(
                new_candidates, legacy,
                "no-index candidate pool mismatch for template {}",
                template.id
            );
        }
    }
}
