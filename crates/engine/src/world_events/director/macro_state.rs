//! Schedule boundaries, macro modifier recomputation and active event kinds.

use super::{MAX_FEE_CUT_BPS, occurrence_start};

use super::super::state::{MacroState, WorldEvent};
use crate::world::World;

use super::DIRECTOR_SLOT_MS;

impl World {
    pub(super) fn process_event_schedule(&mut self, now_ms: i64) {
        let templates: Vec<super::super::content::WorldEventTemplate> =
            self.world_events.content.world_events.clone();
        for template in templates {
            let start = occurrence_start(&template, now_ms);
            let previous = self
                .world_events
                .last_world_period
                .get(&template.id)
                .copied();
            if previous.is_some_and(|prev| prev >= start) {
                continue;
            }
            self.world_events
                .last_world_period
                .insert(template.id.clone(), start);
            if template.kind == "day_cycle" {
                continue;
            }
            let _ =
                self.start_world_template_event(&template, "schedule", start.max(now_ms), false);
            if template.kind != "weekly_reset" {
                let event = self
                    .world_events
                    .events
                    .iter()
                    .rev()
                    .find(|event| event.template_id == template.id)
                    .cloned();
                if let Some(event) = event {
                    self.apply_event_instance(&event.id);
                    let _ = self.publish_event_article(&event, now_ms);
                    self.notify_world_event_start(&event, "schedule", now_ms);
                }
            }
        }
        let current_slot = now_ms.div_euclid(DIRECTOR_SLOT_MS);
        if let Some(last_slot) = self.world_events.last_director_slot {
            if current_slot > last_slot {
                let start_slot = last_slot.saturating_add(1);
                let span = current_slot.saturating_sub(start_slot).min(2_000);
                for offset in 0..=span {
                    let slot = start_slot.saturating_add(offset);
                    let slot_now = slot.saturating_mul(DIRECTOR_SLOT_MS);
                    let _ = self.run_director_slot(
                        slot,
                        slot_now.max(now_ms.min(slot_now.saturating_add(DIRECTOR_SLOT_MS - 1))),
                    );
                }
            }
            self.world_events.last_director_slot = Some(current_slot);
        } else {
            self.world_events.last_director_slot = Some(current_slot);
        }
        // Guaranteed daily market beat: every game day gets lively content
        // once the 12h slots have had their chance, with deterministic
        // catch-up across idle restarts and no duplicate day runs.
        let day = crate::progression::time::day_index(now_ms);
        if self.world_events.last_daily_beat_day != Some(day) {
            self.world_events.last_daily_beat_day = Some(day);
            let day_start = crate::progression::time::day_start_ms(now_ms);
            let day_end = day_start.saturating_add(crate::progression::time::DAY_MS);
            // Booms have their own faster cadence; the daily beat guarantees
            // flash/macro policy variety on every game day regardless.
            let started_today = self.world_events.events.iter().any(|event| {
                matches!(event.tier.as_str(), "flash" | "macro")
                    && event.start_at_ms >= day_start
                    && event.start_at_ms < day_end
            });
            if !started_today {
                let _ = self.run_daily_market_beat(day, now_ms);
            }
        }
    }

    /// Finalizes events whose end timestamp has passed (idempotent).
    pub(super) fn finalize_ended_events(&mut self, now_ms: i64) {
        let ended: Vec<String> = self
            .world_events
            .events
            .iter()
            .filter(|event| !event.finalized && now_ms >= event.end_at_ms)
            .map(|event| event.id.clone())
            .collect();
        if ended.is_empty() {
            return;
        }
        for id in ended {
            if let Some(event) = self.world_events.events.iter_mut().find(|e| e.id == id) {
                event.finalized = true;
            }
        }
        self.recompute_macro_state(now_ms);
        self.sync_active_event_kinds(now_ms);
    }

    /// Recomputes aggregate macro modifiers from active event instances.
    pub fn recompute_macro_state(&mut self, now_ms: i64) {
        let active: Vec<WorldEvent> = self
            .world_events
            .events
            .iter()
            .filter(|event| event.is_active(now_ms))
            .cloned()
            .collect();
        let mut state = MacroState::default();
        let mut lock_acc = 10_000i64;
        let mut market_cut = 0i64;
        let mut exchange_cut = 0i64;
        let mut external_uplift = 0i64;
        let mut supply_uplift = 0i64;
        let mut intake_quota = 10_000i64;
        let mut bot_quote = 10_000i64;
        let mut sentiment = 0i64;
        let mut liquidity: Option<String> = None;
        let mut active_ids = Vec::new();
        for event in &active {
            if event.tier != "macro" {
                continue;
            }
            if !active_ids.contains(&event.id) {
                active_ids.push(event.id.clone());
            }
            let effect = &event.effects;
            if effect.external_demand_multiplier_bps > 10_000 {
                external_uplift =
                    external_uplift.saturating_add(effect.external_demand_multiplier_bps - 10_000);
            }
            let trade_lock_bps = effect.effective_trade_lock_multiplier_bps();
            if trade_lock_bps != 10_000 {
                lock_acc = crate::valuation::mul_div_sat(lock_acc, trade_lock_bps, 10_000)
                    .clamp(1_000, 100_000);
            }
            market_cut = market_cut.saturating_add(effect.market_fee_cut_bps);
            exchange_cut = exchange_cut.saturating_add(effect.exchange_fee_cut_bps);
            if let Some(supply) = effect.extra_ints.get("supply_multiplier_bps")
                && *supply > 10_000
            {
                supply_uplift = supply_uplift.saturating_add(*supply - 10_000);
            }
            if let Some(quota) = effect.extra_ints.get("intake_quota_multiplier_bps")
                && *quota > 0
            {
                intake_quota = intake_quota.min(*quota).clamp(2_500, 10_000);
            }
            if let Some(quotes) = effect.extra_ints.get("bot_quote_multiplier_bps")
                && *quotes > 0
            {
                bot_quote = bot_quote.min(*quotes).clamp(2_000, 10_000);
            }
            sentiment = sentiment.saturating_add(
                effect
                    .extra_ints
                    .get("sentiment_shift_bps")
                    .copied()
                    .unwrap_or(0),
            );
            if let Some(condition) = &effect.liquidity_condition {
                liquidity = Some(condition.clone());
            }
        }
        active_ids.sort();
        active_ids.dedup();
        state.active_macro_ids = active_ids;
        state.external_demand_multiplier_bps = 10_000i64
            .saturating_add(external_uplift)
            .clamp(5_000, 30_000);
        state.supply_multiplier_bps = 10_000i64.saturating_add(supply_uplift).clamp(5_000, 30_000);
        state.trade_lock_multiplier_bps = lock_acc;
        state.market_fee_cut_bps = market_cut.clamp(0, MAX_FEE_CUT_BPS);
        state.exchange_fee_cut_bps = exchange_cut.clamp(0, MAX_FEE_CUT_BPS);
        state.intake_quota_multiplier_bps = intake_quota;
        state.bot_quote_multiplier_bps = bot_quote;
        state.sentiment_shift_bps = sentiment.clamp(-2_000, 2_000);
        state.liquidity_condition = liquidity.unwrap_or_else(|| "normal".to_string());
        state.season = if active.iter().any(|e| e.kind == "vault_anniversary") {
            "anniversary".to_string()
        } else {
            "standard".to_string()
        };
        self.world_events.macro_state = state.clone();
        self.active_trade_lock_multiplier_bps =
            Some(u64::try_from(state.trade_lock_multiplier_bps.max(0)).unwrap_or(10_000));
    }

    /// Synchronises the Task 8 active-world-event-kinds hook (R10).
    pub fn sync_active_event_kinds(&mut self, now_ms: i64) {
        let kinds = self.current_active_event_kinds(now_ms);
        self.set_active_event_kinds(&kinds);
    }

    /// Multiplier for Quiet Desk leak chances from active macro/exposé events.
    #[must_use]
    pub fn quiet_leak_chance_multiplier_bps(&self) -> i64 {
        let mut acc = 10_000i64;
        for event in self
            .world_events
            .events
            .iter()
            .filter(|event| event.is_active(self.world_time_ms))
        {
            let multiplier = event
                .effects
                .effective_leak_chance_multiplier_bps()
                .max(10_000);
            acc = crate::valuation::mul_div_sat(acc, multiplier, 10_000).clamp(10_000, 50_000);
        }
        acc
    }

    /// Effective market seller fee cut in bps (non-negative, capped).
    #[must_use]
    pub fn market_fee_cut_bps(&self) -> i64 {
        self.world_events
            .macro_state
            .market_fee_cut_bps
            .clamp(0, MAX_FEE_CUT_BPS)
    }

    /// Effective Exchange commission cut in bps (non-negative, capped).
    #[must_use]
    pub fn exchange_fee_cut_bps(&self) -> i64 {
        self.world_events
            .macro_state
            .exchange_fee_cut_bps
            .clamp(0, MAX_FEE_CUT_BPS)
    }

    /// Effective Exchange commission rate in bps after macro fee adjustments.
    #[must_use]
    pub fn exchange_commission_bps(&self) -> i64 {
        let base = i64::try_from(self.rules.fees.exchange_commission_bps).unwrap_or(300);
        base.saturating_sub(self.exchange_fee_cut_bps()).max(0)
    }

    /// Effective vault intake quota multiplier in bps (macro squeeze).
    #[must_use]
    pub fn vault_intake_quota_multiplier_bps(&self) -> i64 {
        self.world_events
            .macro_state
            .intake_quota_multiplier_bps
            .clamp(2_500, 10_000)
    }
}
