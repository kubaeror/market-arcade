use super::super::BotFirm;
use super::opportunities::BotOpportunityQueues;
use super::state::BotActionOutcome;
use crate::world::World;

impl World {
    /// Realized Vault retail/buyback action (bounded indexed selection).
    pub(crate) fn bot_vault_venue_action(
        &mut self,
        firm: &BotFirm,
        opp: &BotOpportunityQueues,
        _tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        let mut attempted = false;
        let mut candidates: Vec<String> = firm
            .focus_skus
            .iter()
            .chain(opp.hot_skus.iter())
            .chain(opp.gap_skus.iter())
            .filter(|sku| {
                self.catalog.sku(sku).is_some_and(|meta| {
                    meta.stackable && !matches!(meta.category.as_str(), "cases_capsules" | "keys")
                }) && self.is_sku_tradable(sku)
            })
            .cloned()
            .collect();
        candidates.sort();
        candidates.dedup();
        for sku in candidates.into_iter().take(4) {
            attempted = true;
            if self.bot_buy_vault_sku(&firm.id, &sku, 1, now_ms) {
                return BotActionOutcome::Success;
            }
        }
        let allow_sell = matches!(
            firm.archetype.as_str(),
            "market_maker" | "flipper" | "sniper" | "casual_cohort"
        );
        if allow_sell && let Some((sku, qty)) = self.bot_unlocked_stack(&firm.actor_id, None) {
            let sell_qty = qty.clamp(1, 2);
            attempted = true;
            if self.bot_sell_vault_sku(&firm.id, &sku, sell_qty, now_ms) {
                return BotActionOutcome::Success;
            }
        }
        if attempted {
            BotActionOutcome::Failed
        } else {
            BotActionOutcome::Skipped
        }
    }

    /// Shared Games Arcade hook (cases/battle/upgrader) routed through the
    /// T54 demand planner. Generated agents are gated by `game_demand` config;
    /// disabled mode preserves the legacy profile-only 3-phase behavior.
    pub(crate) fn bot_games_venue_action(
        &mut self,
        firm: &BotFirm,
        tick_index: u64,
        now_ms: i64,
    ) -> BotActionOutcome {
        self.bot_game_demand_games_action(firm, tick_index, now_ms)
    }
}
