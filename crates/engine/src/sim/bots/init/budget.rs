#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    /// Marks the budget spent/reset on week rollovers and refreshes live
    /// accounting after the new-week spend reset.
    pub fn bot_roll_week(&mut self, firm_id: &str, now_ms: i64) {
        let week = crate::progression::time::week_index(now_ms);
        let actor_id = self
            .bots
            .bots
            .get(firm_id)
            .filter(|bot| bot.week_index != week)
            .map(|bot| bot.actor_id.clone());
        let Some(actor_id) = actor_id else {
            return;
        };
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.week_index = week;
            bot.weekly_spent_cents = 0;
        }
        let _ = self.refresh_agent_accounting(&actor_id);
        let net_worth = self.bot_net_worth_cents(&actor_id);
        let external = self
            .bots
            .bots
            .get(firm_id)
            .map_or(0, |bot| bot.external_inflow_cents);
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.week_start_net_worth_cents = net_worth;
            bot.week_start_external_inflow_cents = external;
        }
    }

    /// Strictly charges a bot's weekly budget. Returns `false` when the firm
    /// is missing/inactive or the charge would exceed its budget; callers must
    /// treat `false` as a rejected action (never ignore it).
    pub(crate) fn bot_charge_budget(&mut self, firm_id: &str, amount_cents: i64) -> bool {
        if amount_cents <= 0 {
            return self.bots.bots.get(firm_id).is_some_and(BotFirm::is_active);
        }
        let actor_id = self
            .bots
            .bots
            .get(firm_id)
            .filter(|bot| bot.is_active())
            .map(|bot| bot.actor_id.clone());
        if let Some(actor_id) = actor_id {
            let _ = self.refresh_agent_accounting(&actor_id);
        }
        let Some(bot) = self.bots.bots.get_mut(firm_id) else {
            return false;
        };
        if !bot.is_active()
            || bot.weekly_spent_cents.saturating_add(amount_cents) > bot.weekly_budget_cents
        {
            return false;
        }
        bot.weekly_spent_cents = bot.weekly_spent_cents.saturating_add(amount_cents);
        true
    }

    /// Refunds a previously charged bot budget (failed action or cancelled
    /// unfilled resting order), never below zero.
    pub(crate) fn bot_refund_budget(&mut self, firm_id: &str, amount_cents: i64) {
        if amount_cents <= 0 {
            return;
        }
        if let Some(bot) = self.bots.bots.get_mut(firm_id) {
            bot.weekly_spent_cents = bot.weekly_spent_cents.saturating_sub(amount_cents).max(0);
        }
    }

    /// Fresh weekly budget remaining for a bot, rolling the week if needed.
    pub(crate) fn bot_budget_remaining_fresh(&mut self, firm_id: &str, now_ms: i64) -> i64 {
        self.bot_roll_week(firm_id, now_ms);
        self.bots
            .bots
            .get(firm_id)
            .filter(|bot| bot.is_active())
            .map_or(0, BotFirm::weekly_budget_remaining)
    }
}
