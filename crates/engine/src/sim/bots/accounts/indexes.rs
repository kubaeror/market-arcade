use super::super::BotFirm;
use super::aliases::{canonical_actor_id, firm_prefix_alias};
use super::types::{FormerAgent, FrozenAgentMarker};
use crate::world::World;

impl World {
    /// Rebuilds derived runtime indexes after snapshot decode/hydration,
    /// registry initialization and lifecycle transitions while preserving the
    /// persisted bot registry and actor accounts.
    pub(crate) fn rebuild_agent_indexes(&mut self) {
        self.inventory.ensure_owner_index();
        let accounts: Vec<(String, i64)> = self
            .venue_accounts
            .accounts
            .iter()
            .map(|(actor_id, account)| (actor_id.clone(), account.market_cents))
            .collect();
        for (actor_id, market_cents) in accounts {
            if self
                .bots
                .bots
                .values()
                .any(|bot| bot.actor_id.trim() == actor_id)
                || self
                    .bots
                    .former_agents
                    .values()
                    .any(|former| former.actor_id.trim() == actor_id)
            {
                self.market.actor_cash.insert(actor_id, market_cents);
            }
        }
        self.rebuild_agent_alias_indexes();
    }

    /// Incrementally indexes one newly registered bot's actor and legacy
    /// aliases without scanning the full registry.
    pub(crate) fn index_bot_aliases(&mut self, firm_id: &str, actor_id: &str, is_analyst: bool) {
        let actor = actor_id.trim();
        if !actor.is_empty() && !crate::venues::is_legacy_venue_seed_actor(actor) {
            self.agent_actor_index
                .entry(actor.to_string())
                .or_insert_with(|| firm_id.to_string());
            self.agent_alias_index
                .entry(actor.to_string())
                .or_insert_with(|| firm_id.to_string());
        }
        self.agent_alias_index
            .entry(firm_id.to_string())
            .or_insert_with(|| firm_id.to_string());
        if is_analyst {
            let alias = canonical_actor_id(firm_id, true);
            if !crate::venues::is_legacy_venue_seed_actor(&alias) {
                self.agent_alias_index
                    .entry(alias)
                    .or_insert_with(|| firm_id.to_string());
            }
        }
        for alias in [
            canonical_actor_id(firm_id, false),
            firm_prefix_alias(firm_id),
        ] {
            if !crate::venues::is_legacy_venue_seed_actor(&alias) {
                self.agent_alias_index
                    .entry(alias)
                    .or_insert_with(|| firm_id.to_string());
            }
        }
    }

    /// Rebuilds transient O(1) actor/alias → firm indexes without touching
    /// accounts or world revision.
    #[allow(clippy::too_many_lines)]
    pub(crate) fn rebuild_agent_alias_indexes(&mut self) {
        let mut actor_index = std::collections::HashMap::new();
        let mut alias_index = std::collections::HashMap::new();
        let mut entries: Vec<(&String, &BotFirm)> = self.bots.bots.iter().collect();
        entries.sort_by(|a, b| a.0.cmp(b.0));
        for (firm_id, bot) in &entries {
            let actor = bot.actor_id.trim();
            if !actor.is_empty() && !crate::venues::is_legacy_venue_seed_actor(actor) {
                actor_index
                    .entry(actor.to_string())
                    .or_insert_with(|| (*firm_id).clone());
                alias_index
                    .entry(actor.to_string())
                    .or_insert_with(|| (*firm_id).clone());
            }
        }
        let mut formers: Vec<(&String, &FormerAgent)> = self.bots.former_agents.iter().collect();
        formers.sort_by(|a, b| a.0.cmp(b.0));
        for (firm_id, former) in &formers {
            let actor = former.actor_id.trim();
            if !actor.is_empty() && !crate::venues::is_legacy_venue_seed_actor(actor) {
                actor_index
                    .entry(actor.to_string())
                    .or_insert_with(|| (*firm_id).clone());
                alias_index
                    .entry(actor.to_string())
                    .or_insert_with(|| (*firm_id).clone());
            }
        }
        let mut frozen: Vec<(&String, &FrozenAgentMarker)> =
            self.bots.frozen_agents.iter().collect();
        frozen.sort_by(|a, b| a.0.cmp(b.0));
        for (firm_id, marker) in &frozen {
            let actor = marker.actor_id.trim();
            if !actor.is_empty() && !crate::venues::is_legacy_venue_seed_actor(actor) {
                actor_index
                    .entry(actor.to_string())
                    .or_insert_with(|| (*firm_id).clone());
                alias_index
                    .entry(actor.to_string())
                    .or_insert_with(|| (*firm_id).clone());
            }
        }
        for (firm_id, bot) in &entries {
            alias_index
                .entry((*firm_id).clone())
                .or_insert_with(|| (*firm_id).clone());
            for alias in self.firm_legacy_aliases(firm_id) {
                if !crate::venues::is_legacy_venue_seed_actor(&alias) {
                    alias_index
                        .entry(alias)
                        .or_insert_with(|| (*firm_id).clone());
                }
            }
            for alias in bot.former_names.iter().chain(bot.former_slugs.iter()) {
                if !alias.trim().is_empty() {
                    alias_index
                        .entry(alias.clone())
                        .or_insert_with(|| (*firm_id).clone());
                }
            }
        }
        for (firm_id, former) in &formers {
            alias_index
                .entry((*firm_id).clone())
                .or_insert_with(|| (*firm_id).clone());
            for alias in self.firm_legacy_aliases(firm_id) {
                if !crate::venues::is_legacy_venue_seed_actor(&alias) {
                    alias_index
                        .entry(alias)
                        .or_insert_with(|| (*firm_id).clone());
                }
            }
            for alias in former.former_names.iter().chain(former.former_slugs.iter()) {
                if !alias.trim().is_empty() {
                    alias_index
                        .entry(alias.clone())
                        .or_insert_with(|| (*firm_id).clone());
                }
            }
        }
        for (firm_id, marker) in &frozen {
            alias_index
                .entry((*firm_id).clone())
                .or_insert_with(|| (*firm_id).clone());
            for alias in self.firm_legacy_aliases(firm_id) {
                if !crate::venues::is_legacy_venue_seed_actor(&alias) {
                    alias_index
                        .entry(alias)
                        .or_insert_with(|| (*firm_id).clone());
                }
            }
            if !marker.name.trim().is_empty() {
                alias_index
                    .entry(marker.name.clone())
                    .or_insert_with(|| (*firm_id).clone());
            }
        }
        self.agent_actor_index = actor_index.into();
        self.agent_alias_index = alias_index.into();
    }
}
