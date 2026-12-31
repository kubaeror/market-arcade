#![allow(clippy::wildcard_imports)]

use super::*;

use crate::sim::{BotStage, BotVenue, SchedulerStep, TickStagePhase};

impl World {
    /// Ensures bot Armory Pass and redemptions when credits are available.
    /// Returns `true` when at least one real engine mutation occurred.
    pub(crate) fn bot_armory_activity(&mut self, firm_id: &str, now_ms: i64) -> bool {
        self.bot_game_demand_armory_action(firm_id, now_ms)
    }

    /// Main per-tick bot actions entry point. Deterministic sorted ordering and
    /// bounded fair scheduler dispatch (T30).
    pub fn on_sim_bots_actions(&mut self, tick_end_ms: i64) {
        self.on_sim_bots_actions_observed(tick_end_ms, |_, _| {});
    }

    /// Observed variant of [`World::on_sim_bots_actions`]: emits pure
    /// `(BotStage, TickStagePhase::Start/End)` events around each sequential
    /// substage of the normal bot path. Early returns (tick index already
    /// processed, or uninitialized bots with no active profile) emit no events.
    /// The engine performs no timing or I/O; callers may time inside their
    /// observer closure.
    pub fn on_sim_bots_actions_observed<F>(&mut self, tick_end_ms: i64, observer: F)
    where
        F: FnMut(BotStage, TickStagePhase),
    {
        self.on_sim_bots_actions_observed_with_scheduler(tick_end_ms, observer, |_, _, _, _| {});
    }

    /// Observed variant of [`World::on_sim_bots_actions_observed`] that also
    /// forwards pure scheduler step events
    /// `(SchedulerStep, TickStagePhase::Start/End, venue, archetype)` from the
    /// scheduler tick to `scheduler_observer`.
    pub fn on_sim_bots_actions_observed_with_scheduler<F, S>(
        &mut self,
        tick_end_ms: i64,
        mut observer: F,
        mut scheduler_observer: S,
    ) where
        F: FnMut(BotStage, TickStagePhase),
        S: FnMut(SchedulerStep, TickStagePhase, Option<BotVenue>, &str),
    {
        self.bots.book_cache = None;
        self.bots.signal_board = None;
        self.inventory.ensure_owner_index();
        let tick_ms = self.rules.tick_ms.max(1);
        let tick_index = u64::try_from(tick_end_ms.div_euclid(tick_ms)).unwrap_or(0);
        if self.bots.last_tick_index == Some(tick_index) {
            return;
        }
        let active_profiles = self.profiles.iter().any(|profile| !profile.retired);
        if !self.bots.initialized {
            if !active_profiles {
                return;
            }
            self.ensure_bots_initialized(tick_end_ms);
        }
        observer(BotStage::BookCacheInit, TickStagePhase::Start);
        self.bot_book_cache_init_tick();
        observer(BotStage::BookCacheInit, TickStagePhase::End);
        observer(BotStage::SignalBoardRefresh, TickStagePhase::Start);
        self.refresh_agent_signal_board();
        self.prune_agent_model_state(tick_end_ms);
        observer(BotStage::SignalBoardRefresh, TickStagePhase::End);
        observer(BotStage::SchedulerIndex, TickStagePhase::Start);
        let (scheduler_index_rebuilds, active_agents_scanned) =
            self.ensure_scheduler_agent_index(tick_index);
        observer(BotStage::SchedulerIndex, TickStagePhase::End);
        observer(BotStage::Opportunities, TickStagePhase::Start);
        let (opp, scan) = self.bot_opportunities(tick_index);
        observer(BotStage::Opportunities, TickStagePhase::End);
        self.bots.hot_skus.clone_from(&opp.hot_skus);
        observer(BotStage::NpcPrune, TickStagePhase::Start);
        self.games.prune_inactive_npc_actors(&self.bots);
        observer(BotStage::NpcPrune, TickStagePhase::End);
        observer(BotStage::SchedulerTick, TickStagePhase::Start);
        self.bot_run_scheduler_tick_observed(
            tick_index,
            tick_end_ms,
            &opp,
            scan,
            scheduler_index_rebuilds,
            active_agents_scanned,
            &mut scheduler_observer,
        );
        observer(BotStage::SchedulerTick, TickStagePhase::End);
        self.bots.book_cache = None;
        self.bots.signal_board = None;
        self.bots.last_tick_index = Some(tick_index);
    }

    /// Initial deterministic market-maker liquidity and collector interest.
    pub fn bots_seed_initial_liquidity(&mut self, now_ms: i64) {
        let ids: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.archetype == "market_maker")
            .map(|bot| bot.id.clone())
            .collect();
        for firm_id in ids {
            let Some(firm) = self.bots.bots.get(&firm_id).cloned() else {
                continue;
            };
            self.bot_market_maker(&firm, &firm.focus_skus.clone(), now_ms);
        }
        let collectors: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.archetype == "collector_fund")
            .map(|bot| bot.id.clone())
            .collect();
        for firm_id in collectors.into_iter().take(2) {
            self.bot_collector_initial_wanted(&firm_id, now_ms);
        }
    }
}
