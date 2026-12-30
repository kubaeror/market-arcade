use super::super::super::{BotFirm, BotGameDemandMetrics};
use super::types::GameDemandAction;
use crate::games::GameActorKind;
use crate::world::World;

impl World {
    /// Bounded cumulative NPC game-demand metrics (zero when never enabled).
    #[must_use]
    pub fn game_demand_metrics(&self) -> &BotGameDemandMetrics {
        &self.bots.game_demand.metrics
    }

    /// Tick-boundary end timestamp for `tick_index` (`(tick_index + 1) * tick_ms`),
    /// matching the scheduler's `now_ms = tick_end_ms` convention.
    #[must_use]
    pub fn game_demand_tick_end_ms(&self, tick_index: u64) -> i64 {
        i64::try_from(tick_index.saturating_add(1))
            .unwrap_or(i64::MAX)
            .saturating_mul(self.rules.tick_ms.max(1))
    }

    /// Deterministic NPC demand score in bps for `actor_id` / action key at
    /// tick boundary `tick_index` (`now_ms = (tick_index + 1) * tick_ms`).
    /// Returns `None` when `simulation.game_demand.enabled` is false or the
    /// actor/action is unknown. Read-only diagnostic hook (T50/T58/T54).
    #[must_use]
    pub fn game_demand_score_bps(
        &self,
        actor_id: &str,
        action: &str,
        tick_index: u64,
    ) -> Option<i64> {
        self.game_demand_score_bps_at(
            actor_id,
            action,
            tick_index,
            self.game_demand_tick_end_ms(tick_index),
        )
    }

    /// Deterministic NPC demand score with explicit game time `now_ms`
    /// (normally the tick boundary end passed by the scheduler/action hooks).
    /// Returns `None` when game demand is disabled or actor/action is unknown.
    #[must_use]
    pub fn game_demand_score_bps_at(
        &self,
        actor_id: &str,
        action: &str,
        tick_index: u64,
        now_ms: i64,
    ) -> Option<i64> {
        if !self.rules.simulation.game_demand.enabled {
            return None;
        }
        let action = GameDemandAction::parse(action)?;
        let actor = self.resolve_game_actor(actor_id).ok()?;
        let firm_id = actor.firm_id?;
        let firm = self.bots.bots.get(&firm_id)?;
        if !firm.is_active() {
            return None;
        }
        let hot = self.bots.hot_skus.clone();
        Some(self.compute_game_demand_score(firm, action, tick_index, now_ms, &hot))
    }

    /// Calendar activity multiplier actually used by the Games demand path for
    /// `actor_id` at tick boundary `tick_index` (`now_ms = tick_end_ms`).
    #[must_use]
    pub fn game_demand_calendar_multiplier_bps(
        &self,
        actor_id: &str,
        tick_index: u64,
    ) -> Option<i64> {
        if !self.rules.simulation.game_demand.enabled {
            return None;
        }
        let actor = self.resolve_game_actor(actor_id).ok()?;
        let firm_id = actor.firm_id?;
        let firm = self.bots.bots.get(&firm_id)?;
        if !firm.is_active() {
            return None;
        }
        Some(self.calendar_activity_multiplier_bps(
            self.game_demand_tick_end_ms(tick_index),
            Some(&firm.archetype),
            Some("games"),
        ))
    }

    /// Whether an active autonomous agent is eligible for Games venue demand
    /// scheduling when `game_demand.enabled` is on.
    #[must_use]
    pub(crate) fn bot_game_demand_agent_eligible(&self, firm: &BotFirm) -> bool {
        firm.is_active()
            && !firm.is_analyst
            && self.rules.simulation.game_demand.enabled
            && (self.rules.simulation.game_demand.cases_enabled
                || self.rules.simulation.game_demand.battles_enabled
                || self.rules.simulation.game_demand.upgrader_enabled)
    }

    /// Deterministic per-archetype demand score for diagnostics (used by tests
    /// and future T50/T58 read models) without mutating state.
    #[must_use]
    pub fn npc_game_demand_score_bps(
        &self,
        actor_id: &str,
        action: GameDemandAction,
        tick_index: u64,
    ) -> Option<i64> {
        let actor = self.resolve_game_actor(actor_id).ok()?;
        if actor.kind != GameActorKind::Agent {
            return None;
        }
        let firm_id = actor.firm_id?;
        let firm = self.bots.bots.get(&firm_id)?;
        if !firm.is_active() || !self.rules.simulation.game_demand.enabled {
            return None;
        }
        let hot = self.bots.hot_skus.clone();
        Some(self.compute_game_demand_score(
            firm,
            action,
            tick_index,
            self.game_demand_tick_end_ms(tick_index),
            &hot,
        ))
    }
}
