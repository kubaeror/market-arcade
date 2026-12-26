//! Isolated per-firm agent accounts and the canonical firm actor resolver.
//!
//! Every registered simulation firm owns a unique canonical actor id
//! (`bot_<firm_id>`, analysts `bot_analyst_<firm_id>`) and its own venue
//! wallets/inventory/orders. Generic legacy venue seed actors
//! (`bot_collector`, `bot_flipper`, `bot_whale`, `bot_sniper`) stay standalone
//! participants and are never aliases of a firm.

use serde::{Deserialize, Serialize};

use super::BotFirm;
use crate::world::World;

/// Lifecycle status of one autonomous firm account.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum AgentStatus {
    /// Active trading firm.
    #[default]
    Active,
    /// Archived former firm (bankrupt or retired); history remains resolvable.
    Former,
    /// Bankrupt former firm.
    Bankrupt,
    /// Explicitly retired firm account.
    Retired,
}

impl AgentStatus {
    /// Maps the persisted `BotFirm.status` string to a typed status.
    #[must_use]
    pub fn from_bot_status(status: &str) -> Self {
        match status.trim() {
            "former" | "inactive" => Self::Former,
            "bankrupt" => Self::Bankrupt,
            "retired" => Self::Retired,
            _ => Self::Active,
        }
    }

    /// Whether this account may trade or act in active venues.
    #[must_use]
    pub const fn is_active(self) -> bool {
        matches!(self, Self::Active)
    }
}

/// Public identity/account projection for one firm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentAccount {
    /// Firm id.
    pub id: String,
    /// Unique canonical actor id (`bot_<firm_id>` / `bot_analyst_<firm_id>`).
    pub actor_id: String,
    /// Lifecycle status.
    pub status: AgentStatus,
}

impl BotFirm {
    /// Typed lifecycle status for this firm.
    #[must_use]
    pub fn agent_status(&self) -> AgentStatus {
        AgentStatus::from_bot_status(&self.status)
    }
}

impl World {
    /// Public account projection for a registered firm.
    #[must_use]
    pub fn agent_account(&self, firm_id: &str) -> Option<AgentAccount> {
        let bot = self.bots.bots.get(firm_id.trim())?;
        let actor_id = self.firm_actor_id(firm_id)?;
        Some(AgentAccount {
            id: bot.id.clone(),
            actor_id,
            status: bot.agent_status(),
        })
    }

    /// All registered firm account projections in deterministic id order.
    #[must_use]
    pub fn agent_accounts(&self) -> Vec<AgentAccount> {
        self.bots
            .bots
            .keys()
            .filter_map(|firm_id| self.agent_account(firm_id))
            .collect()
    }

    fn firm_is_analyst(&self, firm_id: &str) -> bool {
        self.bots.bots.get(firm_id).is_some_and(|bot| {
            bot.is_analyst || bot.archetype == "analyst" || bot.id.starts_with("analyst_")
        }) || self
            .leagues
            .content
            .analysts
            .iter()
            .any(|analyst| analyst.id == firm_id)
    }

    fn firm_legacy_aliases(&self, firm_id: &str) -> Vec<String> {
        let mut aliases = Vec::new();
        if self.firm_is_analyst(firm_id) {
            aliases.push(format!("bot_analyst_{firm_id}"));
        }
        aliases.push(format!("bot_{firm_id}"));
        aliases.push(format!("firm_{firm_id}"));
        aliases.push(firm_id.to_string());
        aliases
    }

    fn alias_owner_claim(&self, alias: &str) -> Option<String> {
        let mut owner: Option<String> = None;
        if self.bots.bots.contains_key(alias) {
            owner = Some(alias.to_string());
        }
        if let Some(actor_owner) = self
            .bots
            .bots
            .iter()
            .filter(|(_, bot)| bot.actor_id.trim() == alias)
            .map(|(id, _)| id)
            .min()
            .cloned()
        {
            owner = Some(match owner {
                Some(old) => old.min(actor_owner),
                None => actor_owner,
            });
        }
        owner
    }

    fn alias_claimed_by_other_firm(&self, alias: &str, firm_id: &str) -> bool {
        self.alias_owner_claim(alias)
            .is_some_and(|owner| owner != firm_id)
    }

    /// Canonical actor aliases for `firm_id`, resolved from the bot/agent
    /// registry plus safe firm-specific legacy aliases. Never includes another
    /// firm's actor or generic legacy venue seed actors.
    #[must_use]
    pub fn firm_actor_aliases(&self, firm_id: &str) -> Vec<String> {
        let firm_id = firm_id.trim();
        if firm_id.is_empty() {
            return Vec::new();
        }
        let mut aliases: Vec<String> = Vec::new();
        let mut push = |alias: String| {
            let alias = alias.trim().to_string();
            if alias.is_empty()
                || crate::venues::is_legacy_venue_seed_actor(&alias)
                || self.alias_claimed_by_other_firm(&alias, firm_id)
                || aliases.contains(&alias)
            {
                return;
            }
            aliases.push(alias);
        };
        if let Some(bot) = self.bots.bots.get(firm_id) {
            push(bot.actor_id.clone());
        }
        for alias in self.firm_legacy_aliases(firm_id) {
            push(alias);
        }
        aliases.sort();
        aliases
    }

    /// Canonical actor id for `firm_id`: the registered actor when present,
    /// otherwise a safe firm-specific legacy alias (preferring an existing
    /// venue account). Generic legacy venue actors never resolve to a firm.
    #[must_use]
    pub fn firm_actor_id(&self, firm_id: &str) -> Option<String> {
        let firm_id = firm_id.trim();
        if firm_id.is_empty() {
            return None;
        }
        let aliases = self.firm_actor_aliases(firm_id);
        if aliases.is_empty() {
            return None;
        }
        if let Some(bot) = self.bots.bots.get(firm_id) {
            let actor = bot.actor_id.trim();
            if !actor.is_empty() && aliases.iter().any(|alias| alias == actor) {
                return Some(actor.to_string());
            }
        }
        let preferred = if self.firm_is_analyst(firm_id) {
            format!("bot_analyst_{firm_id}")
        } else {
            format!("bot_{firm_id}")
        };
        if aliases.iter().any(|alias| alias == &preferred) {
            return Some(preferred);
        }
        if let Some(existing) = aliases.iter().find(|alias| {
            self.venue_accounts.accounts.contains_key(*alias)
                || self.market.actor_cash.contains_key(*alias)
        }) {
            return Some(existing.clone());
        }
        aliases.into_iter().next()
    }

    /// Reverse lookup from an actor id or safe firm alias to its owning firm.
    #[must_use]
    pub fn firm_id_for_actor_alias(&self, actor_id: &str) -> Option<String> {
        let actor_id = actor_id.trim();
        if actor_id.is_empty() || crate::venues::is_legacy_venue_seed_actor(actor_id) {
            return None;
        }
        if let Some((firm_id, _)) = self
            .bots
            .bots
            .iter()
            .find(|(_, bot)| bot.actor_id.trim() == actor_id)
        {
            return Some(firm_id.clone());
        }
        self.bots
            .bots
            .keys()
            .find(|firm_id| {
                self.firm_actor_aliases(firm_id)
                    .iter()
                    .any(|alias| alias == actor_id)
            })
            .cloned()
    }

    /// Whether an actor belongs to a registered firm that is no longer active.
    #[must_use]
    pub fn firm_actor_is_inactive(&self, actor_id: &str) -> bool {
        self.bots
            .bots
            .values()
            .any(|bot| bot.actor_id.trim() == actor_id.trim() && !bot.agent_status().is_active())
    }

    /// Public firm display name resolved from content or the bot registry.
    #[must_use]
    pub fn firm_display_name(&self, firm_id: &str) -> String {
        if let Some(firm) = self.leagues.content.firm(firm_id)
            && !firm.name.trim().is_empty()
        {
            return firm.name.clone();
        }
        if let Some(bot) = self.bots.bots.get(firm_id)
            && !bot.name.trim().is_empty()
        {
            return bot.name.clone();
        }
        firm_id.to_string()
    }

    /// Home categories for a firm from content or the bot registry.
    #[must_use]
    pub fn firm_home_categories(&self, firm_id: &str) -> Vec<String> {
        self.leagues
            .content
            .firm(firm_id)
            .map(|firm| firm.home_categories.clone())
            .or_else(|| {
                self.bots
                    .bots
                    .get(firm_id)
                    .map(|bot| bot.home_categories.clone())
            })
            .unwrap_or_default()
    }

    /// Rebuilds derived runtime indexes after snapshot decode/hydration while
    /// preserving the persisted bot registry and actor accounts.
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
            {
                self.market.actor_cash.insert(actor_id, market_cents);
            }
        }
    }
}
