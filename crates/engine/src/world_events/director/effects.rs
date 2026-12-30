//! Real event channel execution: Vault stock/intake, meta, shocks, fees, locks, leaks, promos and triggers.

use domain::rng::StreamRng;

use crate::mib::MibSignal;
use crate::world::World;

mod effects_kinds;
mod effects_market;

impl World {
    /// Public idempotent event-channel application hook: applies an existing
    /// event instance at most once. Returns `true` only when channels were
    /// newly applied (used by tests/replay guards).
    pub fn apply_event_channels_once(&mut self, event_id: &str) -> bool {
        if !self
            .world_events
            .events
            .iter()
            .any(|event| event.id == event_id)
        {
            return false;
        }
        if self.world_events.applied_event_ids.contains(event_id) {
            return false;
        }
        self.apply_event_instance(event_id);
        true
    }

    #[allow(clippy::too_many_lines)]
    pub(super) fn apply_event_instance(&mut self, event_id: &str) {
        let Some(event) = self
            .world_events
            .events
            .iter()
            .find(|e| e.id == event_id)
            .cloned()
        else {
            return;
        };
        // Double-application guard: event channels (supply minting, shocks,
        // promo creation, signals) must apply at most once per event instance.
        if !self
            .world_events
            .applied_event_ids
            .insert(event_id.to_string())
        {
            return;
        }
        if event.tier == "world" {
            self.apply_world_event(&event);
            if let Some(updated) = self.world_events.active_event(event_id).cloned() {
                self.publish_event_signal(&updated);
            }
            return;
        }
        let serial = self
            .world_events
            .next_event_serial
            .saturating_add(17)
            .wrapping_add(event.start_at_ms.cast_unsigned());
        let mut rng = StreamRng::derive(self.seed, "world_event_effects", serial);
        let (effects, targets, categories, summary) =
            self.event_kind_effects(&event, event_id, &mut rng);
        let mut event_params = event.params.clone();
        if matches!(event.kind.as_str(), "rumor_confirmed" | "rumor_denied")
            && let Some(rumor) = self.world_events.rumors.iter().rev().find(|rumor| {
                rumor.resolved_at_ms == Some(event.start_at_ms)
                    && matches!(rumor.status.as_str(), "confirmed" | "denied")
            })
            && let Some(params) = event_params.as_object_mut()
        {
            params.insert(
                "rumor_id".to_string(),
                serde_json::Value::String(rumor.id.clone()),
            );
            if let Some(sku) = rumor.target_sku.as_deref() {
                params.insert(
                    "target_sku".to_string(),
                    serde_json::Value::String(sku.to_string()),
                );
            }
        }
        // Apply channels.
        if event.kind == "weapon_balance_patch" {
            // Signed patch channels: buff category/targets positive, nerf
            // category/targets negative. `targets` stores buff targets first
            // followed by nerf targets; `buff_target_count` records the split.
            let buff_count = usize::try_from(
                effects
                    .extra_ints
                    .get("buff_target_count")
                    .copied()
                    .unwrap_or(0),
            )
            .unwrap_or(0)
            .min(targets.len());
            let (buff_targets, nerf_targets) = targets.split_at(buff_count);
            if effects.reference_shock_bps != 0 {
                for sku in buff_targets {
                    let _ = self.apply_reference_shock(sku, effects.reference_shock_bps);
                }
                for sku in nerf_targets {
                    let _ = self.apply_reference_shock(sku, -effects.reference_shock_bps);
                }
            }
            let delta = effects.demand_bps / 4;
            if let Some(buff_category) = categories.first().cloned() {
                self.bump_meta_for_targets(buff_targets, &[buff_category], delta);
            }
            if let Some(nerf_category) = categories.get(1).cloned() {
                self.bump_meta_for_targets(nerf_targets, &[nerf_category], -delta);
            }
            if effects.attention_bps != 0 {
                self.emit_mib(MibSignal::AttentionSignal {
                    sku: buff_targets.first().or_else(|| targets.first()).cloned(),
                    score_bps: effects.attention_bps.clamp(0, 10_000),
                    reason: format!("world_event_{}", event.kind),
                    related_id: Some(event.id.clone()),
                });
            }
            if effects.demand_bps != 0 {
                if let Some(sku) = buff_targets.first() {
                    self.emit_mib(MibSignal::DemandSignal {
                        sku: Some(sku.clone()),
                        qty: 0,
                        gross_cents: 0,
                        side: None,
                        source: format!("world_event_{}", event.kind),
                        strength_bps: effects.demand_bps,
                    });
                }
                if let Some(sku) = nerf_targets.first() {
                    self.emit_mib(MibSignal::DemandSignal {
                        sku: Some(sku.clone()),
                        qty: 0,
                        gross_cents: 0,
                        side: None,
                        source: format!("world_event_{}", event.kind),
                        strength_bps: -effects.demand_bps,
                    });
                }
            }
        } else {
            for sku in &targets {
                if effects.reference_shock_bps != 0 {
                    let _ = self.apply_reference_shock(sku, effects.reference_shock_bps);
                }
            }
            self.bump_meta_for_targets(&targets, &categories, effects.demand_bps / 4);
            let first_target = targets.first().cloned();
            if effects.attention_bps != 0 {
                self.emit_mib(MibSignal::AttentionSignal {
                    sku: first_target.clone(),
                    score_bps: effects.attention_bps.clamp(0, 10_000),
                    reason: format!("world_event_{}", event.kind),
                    related_id: Some(event.id.clone()),
                });
            }
            if effects.demand_bps != 0 {
                self.emit_mib(MibSignal::DemandSignal {
                    sku: first_target,
                    qty: 0,
                    gross_cents: 0,
                    side: None,
                    source: format!("world_event_{}", event.kind),
                    strength_bps: effects.demand_bps,
                });
            }
        }
        // Update stored event + article.
        if let Some(stored) = self
            .world_events
            .events
            .iter_mut()
            .find(|e| e.id == event_id)
        {
            stored.effects = effects.clone();
            stored.params = event_params;
            stored.targets.clone_from(&targets);
            stored.categories.clone_from(&categories);
            stored.summary.clone_from(&summary);
            stored.headline.clone_from(&event.name);
        }
        let updated = self
            .world_events
            .events
            .iter()
            .find(|e| e.id == event_id)
            .cloned();
        if let Some(updated_event) = updated {
            let _ = self.publish_event_article(&updated_event, event.start_at_ms);
            self.publish_event_signal(&updated_event);
        }
    }
}
