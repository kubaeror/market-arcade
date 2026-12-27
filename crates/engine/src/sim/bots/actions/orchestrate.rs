#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    /// Ensures bot Armory Pass and redemptions when credits are available.
    /// Returns `true` when at least one real engine mutation occurred.
    pub(crate) fn bot_armory_activity(&mut self, firm_id: &str, now_ms: i64) -> bool {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return false;
        };
        if !firm.is_active() {
            return false;
        }
        let mut acted = false;
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        let price = self.rules.armory.pass_price_cents.max(1);
        let active_passes = self.armory_state_for(&firm.actor_id).map_or(
            0,
            crate::progression::state::PlayerArmoryState::active_pass_count,
        );
        let max_passes = usize::from(self.rules.armory.max_active_passes.max(1));
        if active_passes < max_passes
            && balance >= price.saturating_add(5_000)
            && crate::progression::armory::buy_armory_pass(self, &firm.actor_id, now_ms).is_ok()
        {
            acted = true;
        }
        let credits = self.armory_credits_for(&firm.actor_id);
        if credits > 0 {
            let rotation = crate::progression::armory::current_rotation_index(self);
            let mut offers = crate::progression::armory::armory_offers(self, rotation);
            offers.sort_by_key(|offer| (offer.cost_credits, offer.id.clone()));
            if let Some(offer) = offers
                .iter()
                .find(|offer| i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits)
                && crate::progression::armory::redeem_armory_offer(
                    self,
                    &firm.actor_id,
                    &offer.id,
                    now_ms,
                )
                .is_ok()
            {
                acted = true;
            }
        }
        acted
    }

    /// Main per-tick bot actions entry point. Deterministic sorted ordering and
    /// bounded fair scheduler dispatch (T30).
    pub fn on_sim_bots_actions(&mut self, tick_end_ms: i64) {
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
        self.bot_book_cache_init();
        self.refresh_agent_signal_board();
        let (scheduler_index_rebuilds, active_agents_scanned) =
            self.ensure_scheduler_agent_index(tick_index);
        let (opp, scan) = self.bot_opportunities(tick_index);
        self.bots.hot_skus.clone_from(&opp.hot_skus);
        self.bot_run_scheduler_tick(
            tick_index,
            tick_end_ms,
            &opp,
            scan,
            scheduler_index_rebuilds,
            active_agents_scanned,
        );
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
