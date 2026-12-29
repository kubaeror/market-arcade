//! Tick, day and week hooks, timers and macro read helpers.

use super::WorldEventsState;
use std::collections::BTreeMap;

use domain::rng::StreamRng;
use serde_json::Value;

use super::super::state::{BotTrigger, EventEffects, MAX_BOT_TRIGGERS, MacroState, WorldEvent};
use crate::mib::MibSignal;
use crate::progression::time::{day_index, week_index};
use crate::world::World;

fn market_cap_snapshot(world: &World) -> Vec<(String, i64, i64)> {
    world
        .market
        .skus
        .iter()
        .map(|(sku, state)| (sku.clone(), state.reference_price_cents, state.fvm_cents))
        .collect()
}

fn changed_market_cap_skus(
    before: &[(String, i64, i64)],
    world: &World,
) -> std::collections::BTreeSet<String> {
    let mut changed = std::collections::BTreeSet::new();
    let mut previous = before.iter().peekable();
    for (sku, state) in &world.market.skus {
        while previous
            .peek()
            .is_some_and(|(prev_sku, _, _)| prev_sku.as_str() < sku.as_str())
        {
            changed.insert(previous.next().expect("peeked").0.clone());
        }
        match previous.peek() {
            Some((prev_sku, reference, fvm)) if prev_sku == sku => {
                if *reference != state.reference_price_cents || *fvm != state.fvm_cents {
                    changed.insert(sku.clone());
                }
                previous.next();
            }
            _ => {
                changed.insert(sku.clone());
            }
        }
    }
    for (sku, _, _) in previous {
        changed.insert(sku.clone());
    }
    changed
}

impl World {
    pub(super) fn apply_world_event(&mut self, event: &WorldEvent) {
        let mut effects = EventEffects::default();
        let mut targets: Vec<String> = Vec::new();
        let mut categories: Vec<String> = Vec::new();
        match event.kind.as_str() {
            "armory_rotation" => {
                effects.attention_bps = 3_000;
                effects.flags.push("armory_rotation".to_string());
            }
            "content_update" => {
                effects.attention_bps = 3_500;
                effects.demand_bps = 2_000;
                effects.reference_shock_bps = 150;
                effects.flags.push("content_update".to_string());
                let mut rng = StreamRng::derive(
                    self.seed,
                    "world_event_content",
                    event.start_at_ms.cast_unsigned(),
                );
                categories = self.pick_categories();
                rng.shuffle(&mut categories);
                categories.truncate(2);
                targets = self.pick_skus(&mut rng, &categories, 3, None);
            }
            "major" => {
                effects.attention_bps = 4_000;
                effects.demand_bps = 2_200;
                effects.reference_shock_bps = 100;
                effects.flags.push("major".to_string());
                categories = vec!["stickers".to_string(), "cases_capsules".to_string()];
                let mut rng = StreamRng::derive(
                    self.seed,
                    "world_event_major",
                    event.start_at_ms.cast_unsigned(),
                );
                targets = self.pick_skus(&mut rng, &categories, 3, None);
            }
            _ => {
                effects.attention_bps = 800;
            }
        }
        for sku in &targets {
            if effects.reference_shock_bps != 0 {
                let _ = self.apply_reference_shock(sku, effects.reference_shock_bps);
            }
        }
        self.bump_meta_for_targets(&targets, &categories, effects.demand_bps / 4);
        if effects.attention_bps > 0 {
            self.emit_mib(MibSignal::AttentionSignal {
                sku: targets.first().cloned(),
                score_bps: effects.attention_bps,
                reason: format!("world_schedule_{}", event.kind),
                related_id: Some(event.id.clone()),
            });
        }
        if let Some(stored) = self
            .world_events
            .events
            .iter_mut()
            .find(|e| e.id == event.id)
        {
            stored.effects = effects;
            stored.targets = targets;
            stored.categories = categories;
        }
    }

    pub(crate) fn new_bot_trigger(
        &mut self,
        kind: &str,
        event_id: Option<String>,
        now_ms: i64,
        payload: Value,
    ) -> BotTrigger {
        let serial = self.world_events.next_trigger_serial;
        self.world_events.next_trigger_serial = serial.saturating_add(1);
        BotTrigger {
            id: serial,
            kind: kind.to_string(),
            created_at_ms: now_ms,
            event_id,
            payload,
        }
    }

    /// Drains pending bot triggers for Task 11 (bounded FIFO).
    pub fn drain_bot_triggers(&mut self) -> Vec<BotTrigger> {
        let mut triggers = std::mem::take(&mut self.world_events.pending_bot_triggers);
        if triggers.len() > MAX_BOT_TRIGGERS {
            let overflow = triggers.len() - MAX_BOT_TRIGGERS;
            triggers.drain(0..overflow);
        }
        triggers
    }

    /// Main pure world-events tick hook. Runs day/week boundaries, finalizes
    /// ended events, processes schedule and director slots, newsroom sync and
    /// rivals/analyst/league updates. Idempotent per tick index.
    pub fn on_world_events_tick(&mut self, tick_end_ms: i64) {
        self.ensure_world_events_initialized();
        self.ensure_leagues_initialized();
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.world_events.last_tick_index == Some(tick_index) {
            return;
        }
        self.world_events.last_tick_index = Some(tick_index);
        let now = tick_end_ms;
        let applied_before = self.world_events.applied_event_ids.len();
        let unfinalized_before = self
            .world_events
            .events
            .iter()
            .filter(|event| !event.finalized)
            .count();
        let market_caps_before = market_cap_snapshot(self);
        let day = day_index(now);
        let week = week_index(now);
        // Settle the completed week BEFORE the day-boundary watermark refresh,
        // so league_on_day_boundary cannot overwrite the ended week's snapshot.
        if self.world_events.last_week_index != Some(week) {
            self.on_week_boundary(now);
        }
        if self.world_events.last_day_index != Some(day) {
            self.on_day_boundary(now);
        }
        self.record_daily_login_for_active(now);
        let boom_supply_before: u64 = self
            .world_events
            .active_booms
            .iter()
            .map(|boom| boom.supply_injected_qty)
            .fold(0u64, u64::saturating_add)
            + self
                .world_events
                .boom_history
                .iter()
                .map(|boom| boom.supply_injected_qty)
                .fold(0u64, u64::saturating_add);
        self.process_booms_tick(now);
        let boom_supply_changed = self
            .world_events
            .active_booms
            .iter()
            .map(|boom| boom.supply_injected_qty)
            .fold(0u64, u64::saturating_add)
            + self
                .world_events
                .boom_history
                .iter()
                .map(|boom| boom.supply_injected_qty)
                .fold(0u64, u64::saturating_add)
            != boom_supply_before;
        self.finalize_ended_events(now);
        self.process_event_schedule(now);
        self.news_tick(now);
        self.rivals_tick(now);
        self.analyst_tick(now);
        self.league_tick(now);
        self.narrative_daily_tick(now);
        self.on_realism_tick(now);
        self.on_market_events_tick(now);
        self.signal_diffusion_tick(now);
        self.recompute_macro_state(now);
        self.sync_active_event_kinds(now);
        // World-event/reference shocks can move Vault retail asks and active
        // promo caps after the Market tick sweep; refresh derived desk quotes
        // and re-cancel stale overpriced automated bids/wanted ads only when
        // this tick actually changed the event/boom/promo/reference state,
        // avoiding a full duplicate sweep on every ordinary tick.
        let changed_skus = changed_market_cap_skus(&market_caps_before, self);
        let applied_changed = self.world_events.applied_event_ids.len() != applied_before;
        let unfinalized_changed = self
            .world_events
            .events
            .iter()
            .filter(|event| !event.finalized)
            .count()
            != unfinalized_before;
        let full_caps_sweep = boom_supply_changed
            || applied_changed
            || unfinalized_changed
            || changed_skus.len() > 64;
        let caps_changed = full_caps_sweep || !changed_skus.is_empty();
        if caps_changed {
            if full_caps_sweep {
                self.requote_liquidity(now);
                self.cancel_overpriced_automated_buy_orders_tick(now);
                self.cancel_undervalued_automated_sell_orders_tick(now);
                self.cancel_overpriced_automated_wanted_ads_tick(now);
            } else {
                self.requote_liquidity_for_skus(now, &changed_skus);
                for sku in &changed_skus {
                    self.cancel_overpriced_automated_buy_orders_for_sku(sku, now);
                    self.cancel_undervalued_automated_sell_orders_for_sku(sku, now);
                    self.cancel_overpriced_automated_wanted_ads_for_sku(sku, now);
                }
            }
        }
    }

    /// Alias exposed for Task 11 tick orchestrator.
    pub fn on_tick(&mut self, tick_end_ms: i64) {
        self.on_world_events_tick(tick_end_ms);
    }

    /// Day boundary hook (idempotent per game day): analyst consensus and
    /// sentiment poll, daily rumors, headlines, rival offers and league
    /// current-week tracking.
    pub fn on_day_boundary(&mut self, now_ms: i64) {
        let day = day_index(now_ms);
        if self.world_events.last_day_index == Some(day) {
            return;
        }
        self.world_events.last_day_index = Some(day);
        self.record_portfolio_day_history(now_ms);
        self.on_analyst_day_boundary(now_ms);
        self.news_on_day_boundary(now_ms);
        self.rivals_on_day_boundary(now_ms);
        self.league_on_day_boundary(now_ms);
        self.recompute_macro_state(now_ms);
        self.sync_active_event_kinds(now_ms);
    }

    /// Week boundary hook (idempotent per game week): settles the completed
    /// league week, builds and archives The Vault Gazette issue, applies
    /// Featured provenance hooks and runs weekly rival/firm report tasks.
    pub fn on_week_boundary(&mut self, now_ms: i64) {
        self.ensure_world_events_initialized();
        self.ensure_leagues_initialized();
        let week = week_index(now_ms);
        let previous = self.world_events.last_week_index.unwrap_or(week);
        if previous == week {
            return;
        }
        for reported_week in previous..week {
            let _ = self.league_settle_week(reported_week, now_ms);
            let _ = self.generate_gazette_for_week(reported_week, now_ms);
            self.rivals_on_week_boundary(reported_week, now_ms);
            self.league_on_week_boundary_after_settle(reported_week, now_ms);
        }
        self.world_events.last_week_index = Some(week);
        self.leagues.last_week_index = Some(week);
        self.news_on_week_boundary(now_ms);
        self.recompute_macro_state(now_ms);
        self.sync_active_event_kinds(now_ms);
    }

    /// Runs the events tick hook from top-level Task 11 style.
    pub fn world_events_tick(&mut self, tick_end_ms: i64) {
        self.on_world_events_tick(tick_end_ms);
    }

    /// Returns the active macro state snapshot.
    #[must_use]
    pub fn macro_state(&self) -> MacroState {
        self.world_events.macro_state.clone()
    }

    /// Returns the stored event calendar state for read models.
    #[must_use]
    pub fn world_events_state(&self) -> &WorldEventsState {
        &self.world_events
    }

    /// Returns all macro/policy modifiers as a map for Task 11 / server reads.
    #[must_use]
    pub fn macro_modifiers(&self) -> BTreeMap<String, i64> {
        let state = &self.world_events.macro_state;
        BTreeMap::from([
            (
                "external_demand_multiplier_bps".to_string(),
                state.external_demand_multiplier_bps,
            ),
            (
                "supply_multiplier_bps".to_string(),
                state.supply_multiplier_bps,
            ),
            (
                "trade_lock_multiplier_bps".to_string(),
                self.trade_lock_multiplier_bps(),
            ),
            ("market_fee_cut_bps".to_string(), self.market_fee_cut_bps()),
            (
                "exchange_fee_cut_bps".to_string(),
                self.exchange_fee_cut_bps(),
            ),
            (
                "intake_quota_multiplier_bps".to_string(),
                state.intake_quota_multiplier_bps,
            ),
            (
                "bot_quote_multiplier_bps".to_string(),
                state.bot_quote_multiplier_bps,
            ),
            ("sentiment_shift_bps".to_string(), state.sentiment_shift_bps),
        ])
    }
}
