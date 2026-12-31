//! Engine integration for T43 heterogeneous agent models: World read helpers,
//! model-input construction from T40/T42/supply/regime/news signals, signal
//! and learning delivery hooks for T53/T44/T50/T58.

use std::collections::BTreeSet;

use crate::valuation::mul_div_sat;
use crate::world::World;

use super::super::models::{
    AgentBehaviorProfile, AgentModelInputs, AgentModelMetrics, AgentModelReadView, AgentModelState,
    AgentOrderIntention, AgentOrderSide, AgentPublicSignalBoard, AgentReservationQuote,
    AgentSignalKind, MAX_LEARNED_WEIGHT_DELTA_BPS, MAX_PERSISTED_LEARNING_STEPS,
    SIGNAL_BOARD_SCAN_LIMIT, agent_model_private_noise_bps, casual, collector,
    compute_agent_order_intention, compute_agent_reservation_quote, market_maker,
};
use super::super::{BotFirm, fnv1a_local};

/// Maximum learning step applied by one realized outcome in bps.
const MAX_LEARNING_STEP_PER_OUTCOME_BPS: i64 = 150;

type ProfileKey = (i64, i64, i64, i64, u32, u16, i64, i64, i64);

impl World {
    fn model_config(&self) -> &domain::content::config::SimulationAgentModelsConfig {
        &self.rules.simulation.agent_models
    }

    /// Derives the deterministic bounded profile for one firm.
    pub(crate) fn bot_behavior_profile(&self, firm: &BotFirm) -> AgentBehaviorProfile {
        AgentBehaviorProfile::derive(
            &firm.archetype,
            &firm.strategy_traits,
            &firm.risk_profile,
            &firm.id,
            self.model_config(),
        )
    }

    /// Profile for an existing firm id (active or archived).
    #[must_use]
    pub fn agent_behavior_profile(&self, firm_id: &str) -> Option<AgentBehaviorProfile> {
        let bot = self.bots.bots.get(firm_id.trim())?;
        Some(self.bot_behavior_profile(bot))
    }

    /// Profile with persisted learning deltas applied.
    #[must_use]
    pub fn agent_effective_behavior_profile(&self, firm_id: &str) -> Option<AgentBehaviorProfile> {
        let bot = self.bots.bots.get(firm_id.trim())?;
        let base = self.bot_behavior_profile(bot);
        Some(base.with_learning(&bot.model_state, self.model_config()))
    }

    /// Bounded persisted model state for one firm.
    #[must_use]
    pub fn agent_model_state(&self, firm_id: &str) -> Option<&AgentModelState> {
        self.bots
            .bots
            .get(firm_id.trim())
            .map(|bot| &bot.model_state)
    }

    /// Effective borrowed state for a firm (prefers live registry state).
    pub(crate) fn bot_model_state<'a>(&'a self, firm: &'a BotFirm) -> &'a AgentModelState {
        self.bots
            .bots
            .get(&firm.id)
            .map_or(&firm.model_state, |bot| &bot.model_state)
    }

    /// Current tick index from world time.
    fn model_tick(&self, now_ms: i64) -> u64 {
        u64::try_from(now_ms / self.rules.tick_ms.max(1)).unwrap_or(0)
    }

    fn public_signal_for_sku(&self, sku: &str) -> i64 {
        if let Some(board) = &self.bots.signal_board {
            return board.signal_for_sku(sku);
        }
        let config = &self.rules.simulation.agent_models;
        let cap = usize::from(config.max_attention_candidates)
            .min(super::super::models::MAX_SIGNAL_BOARD_ENTRIES);
        let signals: Vec<_> = self
            .mib
            .collected
            .iter()
            .rev()
            .take(SIGNAL_BOARD_SCAN_LIMIT)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        AgentPublicSignalBoard::from_collected_signals(&signals, cap.max(1)).signal_for_sku(sku)
    }

    /// Combined bounded public/private signal in bps visible to `firm` for
    /// `sku` at `now_ms`. Reads only current/past public data (stored analyst
    /// consensus for the current day, collected MIB tail, remembered signals).
    pub(crate) fn bot_public_signal_bps(
        &self,
        firm: &BotFirm,
        sku: &str,
        now_ms: i64,
        extra_signal_bps: i64,
    ) -> i64 {
        if !self.rules.simulation.agent_models.enabled {
            return 0;
        }
        let config = &self.rules.simulation.agent_models;
        let max_dev = i64::try_from(config.max_belief_deviation_bps)
            .unwrap_or(2_500)
            .clamp(0, 10_000);
        let public_board = self.public_signal_for_sku(sku);
        let day = crate::progression::time::day_index(now_ms);
        let analyst = if self.leagues.analyst.consensus_day == day {
            self.leagues
                .analyst
                .consensus
                .get(sku)
                .map_or(0, |snapshot| {
                    snapshot.expected_change_bps.clamp(-2_000, 2_000) / 2
                })
        } else {
            0
        };
        let tick = self.model_tick(now_ms);
        let stored = self.bot_model_state(firm).signal_sum_bps(sku, tick, config);
        public_board
            .saturating_add(analyst)
            .saturating_add(stored)
            .saturating_add(extra_signal_bps.clamp(-2_000, 2_000))
            .clamp(-max_dev, max_dev)
    }

    /// Builds deterministic model inputs from T40/T42/supply/regime/signals.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn bot_model_inputs_for(
        &self,
        firm: &BotFirm,
        sku: &str,
        owned_units: u64,
        target_units: u64,
        now_ms: i64,
        extra_signal_bps: i64,
    ) -> Option<AgentModelInputs> {
        if !self.rules.simulation.agent_models.enabled {
            return None;
        }
        let derived = self.derived_market_state(sku).ok()?;
        let fvm = derived.fvm_cents.max(1);
        let fundamentals_enabled = self.rules.simulation.fundamentals.enabled;
        let fundamental_anchor = if fundamentals_enabled {
            crate::valuation::fundamental::compute_fundamental_anchor_with_fvm(self, sku, fvm)
                .anchor_cents
                .max(1)
        } else {
            fvm
        };
        let tick = self.model_tick(now_ms);
        let config = &self.rules.simulation.agent_models;
        let private_noise = agent_model_private_noise_bps(self.seed, &firm.id, sku, tick, config);
        Some(AgentModelInputs {
            fvm_cents: fvm,
            fundamental_anchor_cents: fundamental_anchor,
            reference_cents: derived.reference_cents.max(1),
            mid_offset_bps: derived.mid_offset_bps,
            momentum_bps: derived.momentum_bps,
            volatility_bps: derived.volatility_bps,
            spread_hint_bps: derived.spread_hint_bps,
            supply_pressure_bps: if fundamentals_enabled {
                self.fundamental_pressure_bps(sku)
            } else {
                0
            },
            public_signal_bps: self.bot_public_signal_bps(firm, sku, now_ms, extra_signal_bps),
            private_noise_bps: private_noise,
            inventory_units: owned_units,
            target_units: target_units.max(1),
            regime_risk_multiplier_bps: super::super::regime_risk_multiplier_bps(
                self.sim_regime_label_ref(),
            ),
            fundamentals_enabled,
        })
    }

    /// Computes the model reservation quote for an action candidate when the
    /// agent-models feature is enabled.
    pub(crate) fn bot_model_quote(
        &self,
        firm: &BotFirm,
        sku: &str,
        owned_units: u64,
        target_units: u64,
        now_ms: i64,
        extra_signal_bps: i64,
    ) -> Option<AgentReservationQuote> {
        if !self.rules.simulation.agent_models.enabled {
            return None;
        }
        let inputs = self.bot_model_inputs_for(
            firm,
            sku,
            owned_units,
            target_units,
            now_ms,
            extra_signal_bps,
        )?;
        let profile = self.bot_behavior_profile(firm);
        let state = self.bot_model_state(firm);
        let config = &self.rules.simulation.agent_models;
        Some(match firm.archetype.as_str() {
            "market_maker" => market_maker::quote(&profile, state, &inputs, config),
            "collector_fund" | "whale" | "unboxer_alchemist" => {
                collector::quote(&profile, state, &inputs, config)
            }
            "casual_cohort" => casual::quote(&profile, state, &inputs, config),
            _ => compute_agent_reservation_quote(&profile, state, &inputs, config),
        })
    }

    fn public_target_units(&self, sku: &str) -> u64 {
        if self.catalog.sku(sku).is_some_and(|meta| meta.stackable) {
            6
        } else {
            2
        }
    }

    /// Read helper: deterministic model inputs for T44 forecast hooks.
    #[must_use]
    pub fn agent_forecast_inputs(&self, firm_id: &str, sku: &str) -> Option<AgentModelInputs> {
        if !self.rules.simulation.agent_models.enabled {
            return None;
        }
        let firm = self.bots.bots.get(firm_id.trim())?;
        let owned = self.bot_owned_units_indexed(&firm.actor_id, sku);
        self.bot_model_inputs_for(
            firm,
            sku,
            owned,
            self.public_target_units(sku),
            self.world_time_ms,
            0,
        )
    }

    /// Read helper: reservation quote for T44/T53/T58.
    #[must_use]
    pub fn agent_reservation_price(
        &self,
        firm_id: &str,
        sku: &str,
    ) -> Option<AgentReservationQuote> {
        let firm = self.bots.bots.get(firm_id.trim())?;
        let inputs = self.agent_forecast_inputs(firm_id, sku)?;
        let profile = self.bot_behavior_profile(firm);
        Some(compute_agent_reservation_quote(
            &profile,
            &firm.model_state,
            &inputs,
            &self.rules.simulation.agent_models,
        ))
    }

    /// Read helper: bounded order intention for T44/T53/T58.
    #[must_use]
    pub fn agent_order_intention(
        &self,
        firm_id: &str,
        sku: &str,
        side: AgentOrderSide,
        base_qty: u64,
    ) -> Option<AgentOrderIntention> {
        let firm = self.bots.bots.get(firm_id.trim())?;
        let inputs = self.agent_forecast_inputs(firm_id, sku)?;
        let profile = self.bot_behavior_profile(firm);
        compute_agent_order_intention(
            &profile,
            &firm.model_state,
            &inputs,
            &self.rules.simulation.agent_models,
            side,
            base_qty,
        )
    }

    /// Bounded focus/attention SKU list for one firm.
    #[must_use]
    pub fn agent_focus_skus(&self, firm_id: &str) -> Vec<String> {
        let Some(firm) = self.bots.bots.get(firm_id.trim()) else {
            return Vec::new();
        };
        let config = &self.rules.simulation.agent_models;
        let limit = if config.enabled {
            let profile = self.bot_behavior_profile(firm);
            usize::from(profile.attention_limit)
                .min(usize::from(config.max_focus_skus_per_agent))
                .max(1)
        } else {
            usize::from(config.max_focus_skus_per_agent).max(1)
        };
        firm.focus_skus.iter().take(limit).cloned().collect()
    }

    /// Read helper for T50/T53/T58: compact model projection for one firm.
    #[must_use]
    pub fn agent_model_read_view(&self, firm_id: &str) -> Option<AgentModelReadView> {
        let firm = self.bots.bots.get(firm_id.trim())?;
        let profile = self.agent_effective_behavior_profile(firm_id)?;
        let state = &firm.model_state;
        Some(AgentModelReadView {
            firm_id: firm.id.clone(),
            archetype: firm.archetype.clone(),
            profile,
            learned_bias_bps: state.learned_bias_bps,
            learned_value_weight_delta_bps: state.learned_value_weight_delta_bps,
            learning_steps: state.learning_steps,
            signal_queue_len: state.signal_memory.len(),
            state_bytes: state.serialized_bytes(),
            last_decision_tick: state.last_decision_tick,
        })
    }

    /// Serialized state size for one agent in bytes.
    #[must_use]
    pub fn agent_model_state_bytes(&self, firm_id: &str) -> Option<usize> {
        self.bots
            .bots
            .get(firm_id.trim())
            .map(|bot| bot.model_state.serialized_bytes())
    }

    /// Total serialized model-state bytes across active agents (T58 budget).
    #[must_use]
    pub fn agent_model_state_bytes_total(&self) -> usize {
        self.bots
            .bots
            .values()
            .filter(|bot| bot.is_active())
            .map(|bot| bot.model_state.serialized_bytes())
            .fold(0usize, usize::saturating_add)
    }

    /// Aggregate model metrics for T50/T58.
    #[must_use]
    pub fn agent_model_metrics(&self) -> AgentModelMetrics {
        let mut metrics = AgentModelMetrics::default();
        let mut distinct: BTreeSet<ProfileKey> = BTreeSet::new();
        for bot in self.bots.bots.values().filter(|bot| bot.is_active()) {
            metrics.active_agents = metrics.active_agents.saturating_add(1);
            let profile = self.bot_behavior_profile(bot);
            let state = &bot.model_state;
            let bytes = state.serialized_bytes();
            if !state.is_empty() {
                metrics.agents_with_state = metrics.agents_with_state.saturating_add(1);
            }
            metrics.total_signal_entries = metrics
                .total_signal_entries
                .saturating_add(state.signal_memory.len());
            metrics.max_signal_queue_len =
                metrics.max_signal_queue_len.max(state.signal_memory.len());
            metrics.total_learning_steps = metrics
                .total_learning_steps
                .saturating_add(u64::from(state.learning_steps));
            if state.learning_steps > 0 {
                metrics.agents_with_learning = metrics.agents_with_learning.saturating_add(1);
            }
            metrics.total_state_bytes = metrics.total_state_bytes.saturating_add(bytes);
            metrics.max_state_bytes = metrics.max_state_bytes.max(bytes);
            metrics.inventory_skew_cap_sum_bps = metrics
                .inventory_skew_cap_sum_bps
                .saturating_add(profile.inventory_skew_bps);
            distinct.insert((
                profile.value_weight_bps,
                profile.momentum_weight_bps,
                profile.risk_aversion_bps,
                profile.private_signal_bias,
                profile.horizon_ticks,
                profile.attention_limit,
                profile.learning_rate_bps,
                profile.contrarian_bps,
                profile.inventory_skew_bps,
            ));
        }
        metrics.distinct_profiles = distinct.len();
        metrics
    }

    /// T53 delivery hook: records one bounded signal into an agent's persisted
    /// queue. Rejects future observation ticks and disabled configs.
    #[allow(clippy::too_many_arguments)]
    pub fn record_agent_signal(
        &mut self,
        firm_id: &str,
        sku: &str,
        delta_bps: i64,
        kind: AgentSignalKind,
        tick: u64,
    ) -> bool {
        if !self.rules.simulation.agent_models.enabled {
            return false;
        }
        let current_tick = self.model_tick(self.world_time_ms);
        if tick > current_tick || sku.trim().is_empty() || delta_bps == 0 {
            return false;
        }
        let current_tick_config = &self.rules.simulation.agent_models;
        let Some(bot) = self.bots.bots.get_mut(firm_id.trim()) else {
            return false;
        };
        if !bot.is_active() {
            return false;
        }
        bot.model_state
            .push_signal(sku, delta_bps, kind, tick, current_tick_config);
        bot.model_state
            .enforce_caps(current_tick_config, current_tick);
        true
    }

    /// T44/T56 hook: records one realized outcome and updates bounded learned
    /// parameters slowly. Rejects future ticks and disabled configs.
    ///
    /// An empty `sku` is an explicit aggregate-only observation (used by
    /// maintenance `realized_pnl` deltas); it updates shared learned beliefs
    /// only and intentionally never writes per-SKU signal memory.
    pub fn record_agent_realized_outcome(
        &mut self,
        firm_id: &str,
        sku: &str,
        realized_edge_bps: i64,
        tick: u64,
    ) -> bool {
        if !self.rules.simulation.agent_models.enabled {
            return false;
        }
        let current_tick = self.model_tick(self.world_time_ms);
        if tick > current_tick {
            return false;
        }
        let aggregate_only = sku.trim().is_empty();
        let profile = match self.bots.bots.get(firm_id.trim()) {
            Some(bot) if bot.is_active() => self.bot_behavior_profile(bot),
            _ => return false,
        };
        let config = &self.rules.simulation.agent_models;
        let max_dev = i64::try_from(config.max_belief_deviation_bps)
            .unwrap_or(2_500)
            .clamp(0, 10_000);
        let outcome = realized_edge_bps.clamp(-2_000, 2_000);
        let raw_step = mul_div_sat(outcome, profile.learning_rate_bps.clamp(0, 10_000), 10_000);
        let mut step = raw_step.clamp(
            -MAX_LEARNING_STEP_PER_OUTCOME_BPS,
            MAX_LEARNING_STEP_PER_OUTCOME_BPS,
        );
        if step == 0 && outcome != 0 && profile.learning_rate_bps > 0 {
            step = if outcome > 0 { 1 } else { -1 };
        }
        let Some(bot) = self.bots.bots.get_mut(firm_id.trim()) else {
            return false;
        };
        let state = &mut bot.model_state;
        state.learned_bias_bps = state
            .learned_bias_bps
            .saturating_add(step)
            .clamp(-max_dev, max_dev);
        let weight_step =
            (step / 2).clamp(-MAX_LEARNED_WEIGHT_DELTA_BPS, MAX_LEARNED_WEIGHT_DELTA_BPS);
        state.learned_value_weight_delta_bps = state
            .learned_value_weight_delta_bps
            .saturating_add(weight_step)
            .clamp(-MAX_LEARNED_WEIGHT_DELTA_BPS, MAX_LEARNED_WEIGHT_DELTA_BPS);
        state.learning_steps = state
            .learning_steps
            .saturating_add(1)
            .min(MAX_PERSISTED_LEARNING_STEPS);
        if aggregate_only
            || state
                .signal_memory
                .iter()
                .any(|entry| entry.sku.trim().is_empty())
        {
            state
                .signal_memory
                .retain(|entry| !entry.sku.trim().is_empty());
        }
        state.clamp_bounds(config);
        true
    }

    /// Ages and clamps live per-agent model state once per bot tick so
    /// in-memory state stays canonical for persistence/snapshots.
    pub(crate) fn prune_agent_model_state(&mut self, now_ms: i64) {
        if !self.rules.simulation.agent_models.enabled {
            return;
        }
        let current_tick = self.model_tick(now_ms);
        let config = &self.rules.simulation.agent_models;
        for bot in self.bots.bots.values_mut() {
            bot.model_state.prune_live_state(config, current_tick);
        }
    }

    /// Hydrates and clamps model state on legacy/loaded snapshots.
    pub(crate) fn hydrate_agent_models(&mut self) {
        let config = &self.rules.simulation.agent_models;
        if !config.enabled {
            for bot in self.bots.bots.values_mut() {
                bot.model_state = AgentModelState::default();
            }
            return;
        }
        let current_tick = self.model_tick(self.world_time_ms);
        for bot in self.bots.bots.values_mut() {
            bot.model_state.enforce_caps(config, current_tick);
        }
    }

    /// Builds the transient per-tick public signal board from collected MIB
    /// signals only (never pending) and stores it on `BotsState`.
    pub(crate) fn refresh_agent_signal_board(&mut self) {
        if !self.rules.simulation.agent_models.enabled {
            self.bots.signal_board = None;
            return;
        }
        let cap = usize::from(self.rules.simulation.agent_models.max_attention_candidates)
            .clamp(1, super::super::models::MAX_SIGNAL_BOARD_ENTRIES);
        let signals: Vec<_> = self
            .mib
            .collected
            .iter()
            .rev()
            .take(SIGNAL_BOARD_SCAN_LIMIT)
            .cloned()
            .collect::<Vec<_>>()
            .into_iter()
            .rev()
            .collect();
        self.bots.signal_board = Some(AgentPublicSignalBoard::from_collected_signals(
            &signals, cap,
        ));
    }

    /// Records the decision tick when a scheduled agent action succeeds.
    pub(crate) fn bot_model_note_decision(&mut self, firm_id: &str, tick: u64) {
        if !self.rules.simulation.agent_models.enabled {
            return;
        }
        let config = &self.rules.simulation.agent_models;
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.model_state.last_decision_tick = Some(tick);
            bot.model_state.clamp_bounds(config);
        }
    }

    /// Small deterministic mixed hash used for per-agent fingerprinting in
    /// tests/read helpers.
    #[must_use]
    pub fn agent_model_fingerprint(firm_id: &str, seed: u64) -> u64 {
        domain::rng::splitmix64(seed ^ fnv1a_local(firm_id.as_bytes()))
    }
}
