//! Deterministic world event director: schedule detection, weighted flash and
//! macro selection with cooldowns, real channel execution, macro modifier
//! recomputation and active event-kind synchronisation (R10).

use domain::rng::StreamRng;

use super::calendar::DIRECTOR_SLOT_MS;
use super::state::{WorldEvent, WorldEventsState};
use crate::error::WorldError;
use crate::progression::time::{DAY_MS, week_index};
use crate::world::World;

mod effects;
mod helpers;
mod macro_state;
mod select;
mod tick;

/// Maximum total fee cut in bps across stacked macro policies.
pub const MAX_FEE_CUT_BPS: i64 = 400;

/// Structured event director trigger handled by Task 11 bots.
#[must_use]
pub fn fire_chance_bps_for_difficulty(world: &World) -> i64 {
    let difficulty = world
        .active_profile()
        .map_or("standard", |profile| profile.difficulty.as_str());
    let multiplier = world
        .rules
        .difficulties
        .get(difficulty)
        .map_or(1_000_000, |anchors| {
            anchors.event_frequency_multiplier_micro
        });
    crate::valuation::mul_div_sat(1_800, multiplier.max(100_000), 1_000_000)
}

impl World {
    /// Hydrates the world content templates and initializes calendar markers.
    /// Legacy snapshots pick up newly added campaign/boom templates, hero
    /// campaigns and a bootstrap boom without resetting the world.
    pub fn hydrate_world_content(&mut self, content: &domain::content::ContentBundle) {
        self.agent_identities = content.agent_identities.clone().into();
        if let Some(value) = content.raw("events") {
            let parsed = super::content::parse_events_content(value);
            // Content templates are static definitions: refresh stale snapshots
            // so legacy worlds pick up new flash/macro/boom/campaign templates
            // without touching world state or the persisted row revision.
            let needs_upgrade = self.world_events.content != parsed;
            if needs_upgrade {
                self.world_events.content = parsed;
            }
        }
        if self.leagues.content.firms.is_empty()
            && let Some(value) = content.raw("firms")
        {
            self.leagues.content = super::content::parse_firms_content(value);
        }
        self.hydrate_predictions_content(content);
        self.hydrate_office_content(content);
        self.ensure_world_events_initialized();
        self.ensure_leagues_initialized();
        // Batch P hydration/seeding: campaigns and the bootstrap boom are
        // seeded with revision-free helpers (no article/revision writes), merge
        // active event kinds without clearing existing state, and preserve
        // pending MIB signals. Bot order/wanted cancellations and wallet side
        // effects are deferred to the first tick (`seed_only`).
        let previous_seed_only = self.seed_only;
        self.seed_only = true;
        self.ensure_vault_campaigns();
        self.ensure_boom_bootstrap();
        self.ensure_vault_campaigns();
        self.seed_only = previous_seed_only;
    }

    fn ensure_world_events_initialized(&mut self) {
        if self.world_events.initialized {
            return;
        }
        let now = self.world_time_ms;
        self.world_events.initialized = true;
        self.world_events.epoch_week_index = week_index(now);
        self.world_events.last_week_index = Some(week_index(now));
        self.world_events.last_day_index = None;
        let slot = now.div_euclid(DIRECTOR_SLOT_MS);
        self.world_events.last_director_slot = Some(slot);
        let periods: Vec<(String, i64)> = self
            .world_events
            .content
            .world_events
            .iter()
            .map(|template| (template.id.clone(), occurrence_start(template, now)))
            .collect();
        for (id, start) in periods {
            self.world_events.last_world_period.insert(id, start);
        }
    }

    fn ensure_leagues_initialized(&mut self) {
        if self.leagues.initialized {
            return;
        }
        self.leagues.initialized = true;
        self.leagues.last_week_index = Some(week_index(self.world_time_ms));
        self.leagues.last_day_index = None;
    }

    /// Triggers a flash or macro event by its content template id (or by kind
    /// when `template_id` matches a kind). Exposed for tests, quests and Task
    /// 11 scenario hooks. Deterministic given the world seed and serial.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::EventNotFound`] when the template id is unknown.
    pub fn trigger_event_template(
        &mut self,
        template_id: &str,
        source: &str,
        now_ms: i64,
    ) -> Result<WorldEvent, WorldError> {
        let flash = self
            .world_events
            .content
            .flash(template_id)
            .cloned()
            .or_else(|| {
                self.world_events
                    .content
                    .flash_events
                    .iter()
                    .find(|template| template.kind == template_id)
                    .cloned()
            });
        if let Some(template) = flash {
            return self.start_flash_event(&template, source, now_ms, false);
        }
        let macro_event = self
            .world_events
            .content
            .macro_event(template_id)
            .cloned()
            .or_else(|| {
                self.world_events
                    .content
                    .macro_events
                    .iter()
                    .find(|template| template.kind == template_id)
                    .cloned()
            });
        if let Some(template) = macro_event {
            return self.start_macro_event(&template, source, now_ms, false);
        }
        let world_template = self
            .world_events
            .content
            .world(template_id)
            .cloned()
            .or_else(|| {
                self.world_events
                    .content
                    .world_events
                    .iter()
                    .find(|template| template.kind == template_id)
                    .cloned()
            });
        if let Some(template) = world_template {
            return self.start_world_template_event(&template, source, now_ms, true);
        }
        let boom_template = self
            .world_events
            .content
            .boom_event(template_id)
            .cloned()
            .or_else(|| self.world_events.content.boom_by_kind(template_id).cloned());
        if let Some(template) = boom_template {
            return self
                .start_boom_template(&template, source, now_ms)
                .ok_or_else(|| WorldError::EventNotFound(template_id.to_string()));
        }
        Err(WorldError::EventNotFound(template_id.to_string()))
    }

    /// Convenience alias: triggers an event by kind or template id.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::EventNotFound`] for unknown kinds.
    pub fn trigger_event_kind(
        &mut self,
        kind: &str,
        now_ms: i64,
    ) -> Result<WorldEvent, WorldError> {
        self.trigger_event_template(kind, "manual", now_ms)
    }
}

pub(super) fn occurrence_start(template: &super::content::WorldEventTemplate, now_ms: i64) -> i64 {
    if template.period_days <= 0 {
        return now_ms;
    }
    let period = template.period_days.saturating_mul(DAY_MS).max(1);
    let offset = template.offset_days.saturating_mul(DAY_MS);
    let index = now_ms.saturating_sub(offset).div_euclid(period);
    let mut start = index.saturating_mul(period).saturating_add(offset);
    let duration = template.duration_ms.max(1);
    if now_ms >= start.saturating_add(duration) {
        start = start.saturating_add(period);
    }
    start
}

pub(super) fn macro_weight(kind: &str) -> i64 {
    match kind {
        "seasonal_demand_surge" => 300,
        "sale_influx" => 280,
        "fee_holiday" => 220,
        "liquidity_squeeze" => 180,
        "trade_hold_reform_fast" => 170,
        "trade_hold_reform_protection" => 110,
        _ => 100,
    }
}

/// Simulation `RegimeState` multiplier for macro event selection (bps).
#[must_use]
pub fn macro_regime_weight_bps(kind: &str, regime: &str) -> i64 {
    match (regime, kind) {
        ("fear" | "crash", "liquidity_squeeze" | "sale_influx") => 18_000,
        ("fear" | "crash", "seasonal_demand_surge" | "fee_holiday") => 6_000,
        ("bull" | "euphoria", "seasonal_demand_surge" | "sale_influx") => 16_000,
        ("bull" | "euphoria", "liquidity_squeeze") => 7_000,
        ("recovery", "fee_holiday" | "trade_hold_reform_fast") => 14_000,
        ("calm", _) => 10_000,
        _ => 9_000,
    }
}

/// Macro event weight using the real simulation regime classifier.
#[must_use]
pub fn macro_weight_for_regime(kind: &str, regime: &str) -> i64 {
    let base = macro_weight(kind).max(1);
    crate::valuation::mul_div_sat(base, macro_regime_weight_bps(kind, regime).max(1), 10_000).max(1)
}

/// Flash event weight using the real simulation regime classifier.
#[must_use]
pub fn flash_weight_for_regime(template: &super::content::FlashEventTemplate, regime: &str) -> i64 {
    let base = template.weight_bps.max(1);
    let favored = template
        .favored_regimes
        .iter()
        .any(|candidate| candidate == regime);
    if favored {
        base.saturating_mul(3)
    } else {
        base
    }
}

pub(super) fn pick_weighted(rng: &mut StreamRng, candidates: &[(String, i64)]) -> Option<String> {
    let total: i64 = candidates.iter().map(|(_, weight)| (*weight).max(1)).sum();
    if total <= 0 || candidates.is_empty() {
        return None;
    }
    let mut roll = rng.range_i64(0, total);
    for (id, weight) in candidates {
        roll -= (*weight).max(1);
        if roll < 0 {
            return Some(id.clone());
        }
    }
    candidates.last().map(|(id, _)| id.clone())
}

pub(super) fn now_anchor(event: &WorldEvent) -> i64 {
    event.start_at_ms
}
