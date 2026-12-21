//! Boom template selection, cooldown/cadence scheduling, bootstrap and start.

use domain::rng::StreamRng;

use super::super::content::BoomEventTemplate;
use super::super::director::flash_weight_for_regime;
use crate::world::World;

impl World {
    fn boom_templates(&self) -> Vec<BoomEventTemplate> {
        self.world_events.content.boom_events.clone()
    }

    pub(super) fn effective_boom_cooldown_ms(&self, template: &BoomEventTemplate) -> i64 {
        let global = i64::try_from(self.rules.booms.cooldown_ms).unwrap_or(172_800_000);
        template.cooldown_ms.max(global).max(0)
    }

    pub(super) fn boom_template_cooldown_ok(&self, template_id: &str, now_ms: i64) -> bool {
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
            && !self
                .world_events
                .active_booms
                .iter()
                .any(|boom| boom.kind == template.kind && boom.is_active_at(now_ms))
    }

    pub(super) fn pick_boom_template(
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
                    &super::super::content::FlashEventTemplate {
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
    /// worlds start a deterministic Sticker Boom immediately if none is active
    /// or past-due. Seed starts do not publish revision-bumping articles.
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
        if !(never_started && !has_history && !has_active) {
            return;
        }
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
            let _ = self.start_boom_template_inner(&template, "schedule", now, false);
        }
    }

    pub(super) fn schedule_next_booms_tick(&mut self, now_ms: i64) {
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
    pub(crate) fn director_boom_candidate(&self, template_id: &str, now_ms: i64) -> Option<i64> {
        let template = self.world_events.content.boom_event(template_id)?;
        if template.weight_bps <= 0 {
            return None;
        }
        if !self.boom_template_cooldown_ok(template_id, now_ms) {
            return None;
        }
        if self
            .world_events
            .active_booms
            .iter()
            .any(|boom| boom.kind == template.kind && boom.is_active_at(now_ms))
        {
            return None;
        }
        if self.active_boom_count(now_ms) >= usize::from(self.rules.booms.max_active.max(1)) {
            return None;
        }
        let regime = self.sim_regime_label();
        let weight = flash_weight_for_regime(
            &super::super::content::FlashEventTemplate {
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
