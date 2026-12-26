#![allow(clippy::wildcard_imports)]

use super::*;

impl World {
    /// Ensures bot Armory Pass and redemptions when credits are available.
    pub(crate) fn bot_armory_activity(&mut self, firm_id: &str, now_ms: i64) {
        let Some(firm) = self.bots.bots.get(firm_id).cloned() else {
            return;
        };
        if !firm.is_active() {
            return;
        }
        let balance = self.venue_balance(&firm.actor_id, Wallet::Vault);
        let price = self.rules.armory.pass_price_cents.max(1);
        let active_passes = self.armory_state_for(&firm.actor_id).map_or(
            0,
            crate::progression::state::PlayerArmoryState::active_pass_count,
        );
        let max_passes = usize::from(self.rules.armory.max_active_passes.max(1));
        if active_passes < max_passes && balance >= price.saturating_add(5_000) {
            let _ = crate::progression::armory::buy_armory_pass(self, &firm.actor_id, now_ms);
        }
        let credits = self.armory_credits_for(&firm.actor_id);
        if credits <= 0 {
            return;
        }
        let rotation = crate::progression::armory::current_rotation_index(self);
        let mut offers = crate::progression::armory::armory_offers(self, rotation);
        offers.sort_by_key(|offer| (offer.cost_credits, offer.id.clone()));
        if let Some(offer) = offers
            .iter()
            .find(|offer| i64::try_from(offer.cost_credits).unwrap_or(i64::MAX) <= credits)
        {
            let _ = crate::progression::armory::redeem_armory_offer(
                self,
                &firm.actor_id,
                &offer.id,
                now_ms,
            );
        }
    }

    /// Main per-tick bot actions entry point. Deterministic sorted ordering.
    pub fn on_sim_bots_actions(&mut self, tick_end_ms: i64) {
        self.bots.book_cache = None;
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
        let hot = self.bot_hot_skus(24);
        self.bots.hot_skus.clone_from(&hot);
        self.bot_book_cache_init();
        let firm_ids: Vec<String> = self.bots.bots.keys().cloned().collect();
        for firm_id in firm_ids {
            let Some(firm) = self.bots.bots.get(&firm_id).cloned() else {
                continue;
            };
            if !firm.is_active() || self.firm_actor_is_inactive(&firm.actor_id) {
                continue;
            }
            self.bot_roll_week(&firm_id, tick_end_ms);
            self.bot_maybe_repay_credit(&firm, tick_end_ms);
            let cadence = archetype_cadence(&firm.archetype).max(1);
            let offset =
                domain::rng::splitmix64(self.seed ^ fnv1a_local(firm_id.as_bytes())) % cadence;
            if !(tick_index + offset).is_multiple_of(cadence) {
                continue;
            }
            match firm.archetype.as_str() {
                "market_maker" => self.bot_market_maker(&firm, &hot, tick_end_ms),
                "flipper" => self.bot_flipper(&firm, &hot, tick_end_ms),
                "sniper" => self.bot_sniper(&firm, &hot, tick_end_ms),
                "collector_fund" => self.bot_collector(&firm, &hot, tick_end_ms),
                "whale" => self.bot_whale(&firm, &hot, tick_end_ms),
                "casual_cohort" => self.bot_casual(&firm, &hot, tick_end_ms),
                "unboxer_alchemist" => self.bot_unboxer(&firm, &hot, tick_end_ms),
                "analyst" => self.bot_analyst(&firm, tick_end_ms),
                _ => {}
            }
            if tick_index % 144 == offset % 144 {
                self.bot_armory_activity(&firm_id, tick_end_ms);
            }
            self.bot_compete_rivals(&firm_id, tick_end_ms);
        }
        let warmed_up = self
            .bots
            .initialized_tick
            .is_none_or(|start| tick_index >= start.saturating_add(8));
        if warmed_up {
            self.bot_venue_activity_for_tick(tick_index, tick_end_ms);
        }
        let regime_label = self.sim_regime_label();
        for bot in self.bots.bots.values_mut() {
            bot.memory.last_regime.clone_from(&regime_label);
        }
        self.bots.book_cache = None;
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
