//! Director flash/macro selection, event starts and slot execution.

use super::{
    fire_chance_bps_for_difficulty, flash_weight_for_regime, macro_weight_for_regime, pick_weighted,
};

use domain::rng::StreamRng;

use super::super::StartNotifyScope;
use super::super::content::{FlashEventTemplate, MacroEventTemplate};
use super::super::state::{EventEffects, MAX_WORLD_EVENTS, WorldEvent};
use crate::error::WorldError;
use crate::progression::time::DAY_MS;
use crate::world::World;

impl World {
    /// Processes schedule period boundaries and director slots up to `now_ms`.
    fn push_event(&mut self, event: WorldEvent) {
        self.world_events.events.push(event);
        if self.world_events.events.len() > MAX_WORLD_EVENTS {
            let overflow = self.world_events.events.len() - MAX_WORLD_EVENTS;
            self.world_events.events.drain(0..overflow);
        }
        self.world_events.prune_start_notified();
        self.world_events.prune_applied_event_ids();
    }

    fn roll_duration(rng: &mut StreamRng, range: &[i64], fallback: i64) -> i64 {
        let min = range.first().copied().unwrap_or(fallback).max(1);
        let max = range.get(1).copied().unwrap_or(min).max(min);
        let rolled = rng.range_i64(min, max.saturating_add(1));
        rolled.max(min)
    }

    pub(super) fn start_flash_event(
        &mut self,
        template: &FlashEventTemplate,
        source: &str,
        now_ms: i64,
        set_cooldown: bool,
    ) -> Result<WorldEvent, WorldError> {
        let serial = self.world_events.next_event_serial;
        self.world_events.next_event_serial = serial.saturating_add(1);
        let mut rng = StreamRng::derive(self.seed, "world_event_duration", serial);
        let duration = Self::roll_duration(&mut rng, &template.duration_range_ms, 3_600_000)
            .max(self.rules.tick_ms.max(1));
        let event = WorldEvent {
            id: format!("wevt_{serial:06}"),
            template_id: template.id.clone(),
            kind: template.kind.clone(),
            name: template.name.clone(),
            description: template.description.clone(),
            tier: "flash".to_string(),
            source: source.to_string(),
            start_at_ms: now_ms,
            end_at_ms: now_ms.saturating_add(duration),
            announced_at_ms: now_ms,
            params: template.params.clone(),
            targets: Vec::new(),
            categories: Vec::new(),
            summary: template.description.clone(),
            headline: template.name.clone(),
            effects: EventEffects::default(),
            news_id: None,
            finalized: false,
            boom_id: None,
        };
        self.push_event(event.clone());
        if set_cooldown || template.cooldown_ms > 0 {
            self.world_events.cooldowns.insert(
                template.id.clone(),
                now_ms.saturating_add(template.cooldown_ms.max(0)),
            );
        }
        self.apply_event_instance(&event.id);
        self.recompute_macro_state(now_ms);
        self.sync_active_event_kinds(now_ms);
        if !self.seed_only && !matches!(source, "manual" | "test") {
            let _ = self.notify_all_profiles_once(
                StartNotifyScope::Event,
                "event_started",
                &event.id,
                &format!("Event live: {}", event.name),
                &event.description,
                now_ms,
            );
        }
        self.world_events
            .active_event(&event.id)
            .cloned()
            .ok_or(WorldError::EventNotFound(event.id))
    }

    pub(super) fn start_macro_event(
        &mut self,
        template: &MacroEventTemplate,
        source: &str,
        now_ms: i64,
        set_cooldown: bool,
    ) -> Result<WorldEvent, WorldError> {
        let serial = self.world_events.next_event_serial;
        self.world_events.next_event_serial = serial.saturating_add(1);
        let mut rng = StreamRng::derive(self.seed, "world_event_duration", serial);
        let duration = Self::roll_duration(&mut rng, &template.duration_range_ms, DAY_MS)
            .max(self.rules.tick_ms.max(1));
        let event = WorldEvent {
            id: format!("wevt_{serial:06}"),
            template_id: template.id.clone(),
            kind: template.kind.clone(),
            name: template.name.clone(),
            description: template.description.clone(),
            tier: "macro".to_string(),
            source: source.to_string(),
            start_at_ms: now_ms,
            end_at_ms: now_ms.saturating_add(duration),
            announced_at_ms: now_ms,
            params: template.params.clone(),
            targets: Vec::new(),
            categories: Vec::new(),
            summary: template.description.clone(),
            headline: template.name.clone(),
            effects: EventEffects::default(),
            news_id: None,
            finalized: false,
            boom_id: None,
        };
        self.push_event(event.clone());
        if set_cooldown {
            self.world_events
                .cooldowns
                .insert(template.id.clone(), now_ms.saturating_add(14 * DAY_MS));
        }
        self.apply_event_instance(&event.id);
        self.recompute_macro_state(now_ms);
        self.sync_active_event_kinds(now_ms);
        if !self.seed_only && !matches!(source, "manual" | "test") {
            let _ = self.notify_all_profiles_once(
                StartNotifyScope::Event,
                "event_started",
                &event.id,
                &format!("Policy live: {}", event.name),
                &event.description,
                now_ms,
            );
        }
        self.world_events
            .active_event(&event.id)
            .cloned()
            .ok_or(WorldError::EventNotFound(event.id))
    }

    pub(super) fn start_world_template_event(
        &mut self,
        template: &super::super::content::WorldEventTemplate,
        source: &str,
        now_ms: i64,
        announce: bool,
    ) -> Result<WorldEvent, WorldError> {
        let serial = self.world_events.next_event_serial;
        self.world_events.next_event_serial = serial.saturating_add(1);
        let event = WorldEvent {
            id: format!("wevt_{serial:06}"),
            template_id: template.id.clone(),
            kind: template.kind.clone(),
            name: template.name.clone(),
            description: template.description.clone(),
            tier: "world".to_string(),
            source: source.to_string(),
            start_at_ms: now_ms,
            end_at_ms: now_ms.saturating_add(template.duration_ms.max(1)),
            announced_at_ms: now_ms,
            params: template.params.clone(),
            targets: Vec::new(),
            categories: Vec::new(),
            summary: template.description.clone(),
            headline: template.name.clone(),
            effects: EventEffects::default(),
            news_id: None,
            finalized: false,
            boom_id: None,
        };
        self.push_event(event.clone());
        if announce {
            self.apply_event_instance(&event.id);
            if let Some(updated) = self.world_events.active_event(&event.id).cloned() {
                let _ = self.publish_event_article(&updated, now_ms);
            }
            self.notify_world_event_start(&event, source, now_ms);
        }
        self.recompute_macro_state(now_ms);
        self.sync_active_event_kinds(now_ms);
        self.world_events
            .active_event(&event.id)
            .cloned()
            .ok_or(WorldError::EventNotFound(event.id))
    }

    /// Notifies profiles when a scheduled Major / Operation (Content Update)
    /// event starts. Shared by direct triggers (`announce = true`) and the
    /// scheduled `process_event_schedule` path; hidden for seed/migration and
    /// manual/test triggers.
    pub(super) fn notify_world_event_start(
        &mut self,
        event: &WorldEvent,
        source: &str,
        now_ms: i64,
    ) {
        if self.seed_only
            || matches!(source, "manual" | "test")
            || !matches!(event.kind.as_str(), "major" | "content_update")
        {
            return;
        }
        let _ = self.notify_all_profiles_once(
            StartNotifyScope::Event,
            "event_started",
            &event.id,
            &format!("World event: {}", event.name),
            &event.description,
            now_ms,
        );
    }

    /// Guaranteed daily market beat: ensures every game day gets at least one
    /// autonomous flash/macro policy when none started yet, respecting all
    /// cooldowns, same-kind active guards and active caps. Deterministic per
    /// game day and idempotent via `last_daily_beat_day`.
    pub fn run_daily_market_beat(&mut self, day: u64, now_ms: i64) -> Option<WorldEvent> {
        let active_flash = self
            .world_events
            .events
            .iter()
            .filter(|event| event.tier == "flash" && event.is_active(now_ms))
            .count();
        let active_macro = self
            .world_events
            .events
            .iter()
            .filter(|event| event.tier == "macro" && event.is_active(now_ms))
            .count();
        let mut rng = StreamRng::derive(self.seed, "world_event_daily_beat", day);
        let regime = self.sim_regime_label();
        if active_macro < 2 && rng.range_i64(0, 100) < 25 {
            let candidates: Vec<(String, i64)> = self
                .world_events
                .content
                .macro_events
                .iter()
                .filter(|template| self.macro_available(&template.id, now_ms))
                .map(|template| {
                    (
                        template.id.clone(),
                        macro_weight_for_regime(&template.kind, &regime),
                    )
                })
                .collect();
            if let Some(id) = pick_weighted(&mut rng, &candidates) {
                let template = self.world_events.content.macro_event(&id)?.clone();
                return self
                    .start_macro_event(&template, "director", now_ms, true)
                    .ok();
            }
        }
        if active_flash >= 3 {
            return None;
        }
        let candidates: Vec<(String, i64)> = self
            .world_events
            .content
            .flash_events
            .iter()
            .filter(|template| self.flash_available(&template.id, now_ms))
            .map(|template| {
                (
                    template.id.clone(),
                    flash_weight_for_regime(template, &regime).max(1),
                )
            })
            .collect();
        let id = pick_weighted(&mut rng, &candidates)?;
        let template = self.world_events.content.flash(&id)?.clone();
        self.start_flash_event(&template, "director", now_ms, true)
            .ok()
    }

    /// Runs one deterministic director slot (game-time slot index = floor(now /
    /// 12h)). Used by the tick hook and directly by tests to verify
    /// determinism and cooldowns.
    pub fn run_director_slot(&mut self, slot_index: i64, now_ms: i64) -> Option<WorldEvent> {
        let active_flash = self
            .world_events
            .events
            .iter()
            .filter(|event| event.tier == "flash" && event.is_active(now_ms))
            .count();
        let active_macro = self
            .world_events
            .events
            .iter()
            .filter(|event| event.tier == "macro" && event.is_active(now_ms))
            .count();
        if active_flash >= 3 && active_macro >= 2 {
            return None;
        }
        let mut rng = StreamRng::derive(
            self.seed,
            "world_event_director",
            slot_index.cast_unsigned(),
        );
        let chance = fire_chance_bps_for_difficulty(self);
        if rng.range_i64(0, 10_000) >= chance {
            return None;
        }
        let choose_macro = active_macro < 2
            && rng.range_i64(0, 100) < 20
            && self
                .world_events
                .content
                .macro_events
                .iter()
                .any(|t| self.macro_available(&t.id, now_ms));
        if choose_macro {
            let sim_regime = self.sim_regime_label();
            let candidates: Vec<(String, i64)> = self
                .world_events
                .content
                .macro_events
                .iter()
                .filter(|t| self.macro_available(&t.id, now_ms))
                .map(|t| (t.id.clone(), macro_weight_for_regime(&t.kind, &sim_regime)))
                .collect();
            let id = pick_weighted(&mut rng, &candidates)?;
            let template = self.world_events.content.macro_event(&id)?.clone();
            return self
                .start_macro_event(&template, "director", now_ms, true)
                .ok();
        }
        if active_flash >= 3 {
            return None;
        }
        let regime = self.sim_regime_label();
        let mut candidates: Vec<(String, i64)> = self
            .world_events
            .content
            .flash_events
            .iter()
            .filter(|t| self.flash_available(&t.id, now_ms))
            .map(|t| (t.id.clone(), flash_weight_for_regime(t, &regime).max(1)))
            .collect();
        for template in &self.world_events.content.boom_events {
            if let Some(weight) = self.director_boom_candidate(&template.id, now_ms) {
                let id = format!("boom:{}", template.id);
                candidates.push((id, weight));
            }
        }
        let id = pick_weighted(&mut rng, &candidates)?;
        if let Some(boom_id) = id.strip_prefix("boom:") {
            let template = self.world_events.content.boom_event(boom_id)?.clone();
            return self.start_boom_template(&template, "director", now_ms);
        }
        let template = self.world_events.content.flash(&id)?.clone();
        self.start_flash_event(&template, "director", now_ms, true)
            .ok()
    }

    fn flash_available(&self, template_id: &str, now_ms: i64) -> bool {
        let cooldown_ok = self
            .world_events
            .cooldowns
            .get(template_id)
            .is_none_or(|until| now_ms >= *until);
        let Some(template) = self.world_events.content.flash(template_id) else {
            return false;
        };
        let not_active = !self
            .world_events
            .events
            .iter()
            .any(|event| event.is_active(now_ms) && event.kind == template.kind);
        cooldown_ok && not_active
    }

    fn macro_available(&self, template_id: &str, now_ms: i64) -> bool {
        let cooldown_ok = self
            .world_events
            .cooldowns
            .get(template_id)
            .is_none_or(|until| now_ms >= *until);
        let not_same_kind = !self
            .world_events
            .content
            .macro_event(template_id)
            .is_some_and(|template| {
                self.world_events
                    .events
                    .iter()
                    .any(|event| event.is_active(now_ms) && event.kind == template.kind)
            });
        cooldown_ok && not_same_kind
    }
}
