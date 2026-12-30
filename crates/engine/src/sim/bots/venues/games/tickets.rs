use std::collections::BTreeSet;

use domain::enums::Wallet;

use super::super::super::{BotFirm, GAME_DEMAND_ACTOR_DAY_MAX};
use super::scoring::demand_roll;
use super::types::{DemandExecution, DemandTicket, GameDemandAction};
use crate::progression::time::day_index;
use crate::world::World;

impl World {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn demand_ticket(
        &mut self,
        firm: &BotFirm,
        action: GameDemandAction,
        tick: u64,
        now_ms: i64,
        estimated_cost_cents: i64,
        estimated_inventory_cents: i64,
        score: i64,
    ) -> Option<DemandTicket> {
        if self.bots.game_demand.metrics.gated_skips == u64::MAX {
            return None;
        }
        let roll = demand_roll(self.seed, &firm.id, action, tick);
        if roll >= score {
            self.record_gated_skip();
            return None;
        }
        let cfg = self.rules.simulation.game_demand.clone();
        let estimated_total = estimated_cost_cents
            .max(0)
            .saturating_add(estimated_inventory_cents.max(0));
        if estimated_total > cfg.max_spend_per_action_cents {
            self.record_cap_skip();
            return None;
        }
        let day = day_index(now_ms);
        {
            let bots = &mut *self.bots;
            let state = &mut bots.game_demand;
            if state.last_tick != Some(tick) {
                state.last_tick = Some(tick);
                state.tick_actions = 0;
            }
            if state.tick_actions >= cfg.max_npc_actions_per_tick {
                state.metrics.cap_skips = state.metrics.cap_skips.saturating_add(1);
                return None;
            }
            let active: BTreeSet<String> = if !state.actor_days.contains_key(&firm.actor_id)
                && state.actor_days.len() >= GAME_DEMAND_ACTOR_DAY_MAX
            {
                bots.bots
                    .values()
                    .filter(|bot| bot.is_active())
                    .map(|bot| bot.actor_id.clone())
                    .collect()
            } else {
                BTreeSet::new()
            };
            let entry = state.prepare_actor_day(&firm.actor_id, &active, day);
            let daily_action_cap = u32::from(cfg.max_actions_per_agent_per_day.max(1));
            if entry.actions >= daily_action_cap {
                state.metrics.cap_skips = state.metrics.cap_skips.saturating_add(1);
                return None;
            }
            if entry.spent_cents.saturating_add(estimated_total) > cfg.max_daily_spend_cents {
                state.metrics.cap_skips = state.metrics.cap_skips.saturating_add(1);
                return None;
            }
            entry.actions = entry.actions.saturating_add(1);
            state.tick_actions = state.tick_actions.saturating_add(1);
            state.metrics.attempted = state.metrics.attempted.saturating_add(1);
        }
        Some(DemandTicket {
            actor_id: firm.actor_id.clone(),
            action,
            day,
            before_balance_cents: self.venue_balance(&firm.actor_id, Wallet::Vault),
            before_revision: self.revision,
            inventory_value_cents: estimated_inventory_cents.max(0),
        })
    }

    pub(super) fn record_gated_skip(&mut self) {
        let metrics = &mut self.bots.game_demand.metrics;
        metrics.gated_skips = metrics.gated_skips.saturating_add(1);
    }

    pub(super) fn record_cap_skip(&mut self) {
        let metrics = &mut self.bots.game_demand.metrics;
        metrics.cap_skips = metrics.cap_skips.saturating_add(1);
    }

    pub(super) fn finish_demand_ticket(
        &mut self,
        ticket: &DemandTicket,
        succeeded: bool,
    ) -> DemandExecution {
        let after_balance = self.venue_balance(&ticket.actor_id, Wallet::Vault);
        let spend = ticket
            .before_balance_cents
            .saturating_sub(after_balance)
            .max(0);
        let inventory_spend = if succeeded {
            ticket.inventory_value_cents
        } else {
            0
        };
        let total_spend = spend.saturating_add(inventory_spend);
        let state = &mut self.bots.game_demand;
        if let Some(entry) = state.actor_days.get_mut(&ticket.actor_id)
            && entry.day == ticket.day
        {
            entry.spent_cents = entry.spent_cents.saturating_add(total_spend);
            entry.inventory_spent_cents =
                entry.inventory_spent_cents.saturating_add(inventory_spend);
        }
        state.metrics.spend_cents = state.metrics.spend_cents.saturating_add(spend);
        state.metrics.inventory_spend_cents = state
            .metrics
            .inventory_spend_cents
            .saturating_add(inventory_spend);
        if succeeded {
            state.metrics.succeeded = state.metrics.succeeded.saturating_add(1);
        } else {
            state.metrics.failed = state.metrics.failed.saturating_add(1);
        }
        let _ = ticket.action;
        DemandExecution {
            succeeded,
            spend_cents: spend,
        }
    }
}
