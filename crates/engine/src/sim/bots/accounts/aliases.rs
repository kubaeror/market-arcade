use super::super::BotFirm;
use super::types::FormerAgent;
use crate::world::World;
use crate::world_events::content::FirmProfile;

/// Known non-agent actor ids that can never be a bot firm's canonical actor.
pub(super) fn is_known_non_agent_actor(actor_id: &str) -> bool {
    actor_id.starts_with("p_")
        || actor_id.starts_with("contact_")
        || actor_id.starts_with("vault_")
        || actor_id.starts_with("house_")
        || actor_id.starts_with("quiet_")
        || matches!(
            actor_id,
            "trade_desk" | "external_sector" | "seed" | "market_maker" | "liquidation"
        )
}

/// Canonical registered actor id for a firm (analyst desks use the analyst
/// prefix; all other firms use `bot_<firm_id>`).
pub(crate) fn canonical_actor_id(firm_id: &str, is_analyst: bool) -> String {
    if is_analyst {
        format!("bot_analyst_{firm_id}")
    } else {
        format!("bot_{firm_id}")
    }
}

/// Legacy `firm_<firm_id>` alias used by older tape/ledger/event payloads.
pub(crate) fn firm_prefix_alias(firm_id: &str) -> String {
    format!("firm_{firm_id}")
}

pub(in crate::sim::bots) fn firm_profile_from_bot(bot: &BotFirm) -> FirmProfile {
    FirmProfile {
        id: bot.id.clone(),
        name: bot.name.clone(),
        archetype: bot.archetype.clone(),
        initials: bot.initials.clone(),
        avatar_color: bot.avatar_color.clone(),
        tagline: bot.tagline.clone(),
        bio: bot.bio.clone(),
        home_categories: bot.home_categories.clone(),
        risk_profile: bot.risk_profile.clone(),
        capital_tier: bot.capital_tier.max(1),
        voice_tone: String::new(),
    }
}

pub(in crate::sim::bots) fn firm_profile_from_former(former: &FormerAgent) -> FirmProfile {
    FirmProfile {
        id: former.id.clone(),
        name: former.name.clone(),
        archetype: former.archetype.clone(),
        initials: former.initials.clone(),
        avatar_color: former.avatar_color.clone(),
        tagline: former.tagline.clone(),
        bio: former.bio.clone(),
        home_categories: former.home_categories.clone(),
        risk_profile: former.risk_profile.clone(),
        capital_tier: former.capital_tier.max(1),
        voice_tone: String::new(),
    }
}

impl World {
    fn firm_is_analyst(&self, firm_id: &str) -> bool {
        self.bots.bots.get(firm_id).is_some_and(|bot| {
            bot.is_analyst || bot.archetype == "analyst" || bot.id.starts_with("analyst_")
        }) || self
            .bots
            .former_agents
            .get(firm_id)
            .is_some_and(|former| former.is_analyst || former.archetype == "analyst")
            || self
                .bots
                .frozen_agents
                .get(firm_id)
                .is_some_and(|frozen| frozen.is_analyst)
            || self
                .leagues
                .content
                .analysts
                .iter()
                .any(|analyst| analyst.id == firm_id)
    }

    pub(super) fn firm_legacy_aliases(&self, firm_id: &str) -> Vec<String> {
        let mut aliases = Vec::new();
        if self.firm_is_analyst(firm_id) {
            aliases.push(canonical_actor_id(firm_id, true));
        }
        aliases.push(canonical_actor_id(firm_id, false));
        aliases.push(firm_prefix_alias(firm_id));
        aliases.push(firm_id.to_string());
        aliases
    }

    fn alias_claimed_by_other_firm(&self, alias: &str, firm_id: &str) -> bool {
        if let Some(owner) = self.agent_alias_index.get(alias) {
            return owner != firm_id;
        }
        // Fallback for direct test/manual registry mutation outside normal
        // register/hydration hooks: only checks registered ids/actors.
        self.bots
            .bots
            .iter()
            .find(|(id, bot)| id.as_str() != firm_id && bot.actor_id.trim() == alias)
            .is_some()
            || self
                .bots
                .former_agents
                .iter()
                .find(|(id, former)| id.as_str() != firm_id && former.actor_id.trim() == alias)
                .is_some()
            || self
                .bots
                .frozen_agents
                .iter()
                .find(|(id, frozen)| id.as_str() != firm_id && frozen.actor_id.trim() == alias)
                .is_some()
            || self.bots.bots.contains_key(alias) && alias != firm_id
    }

    /// Canonical actor aliases for `firm_id`, resolved from the indexed
    /// bot/archive registry plus safe firm-specific legacy aliases. Never
    /// includes another firm's actor or generic legacy venue seed actors.
    #[must_use]
    pub fn firm_actor_aliases(&self, firm_id: &str) -> Vec<String> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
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
        } else if let Some(former) = self.bots.former_agents.get(firm_id) {
            push(former.actor_id.clone());
        } else if let Some(frozen) = self.bots.frozen_agents.get(firm_id) {
            push(frozen.actor_id.clone());
        }
        for alias in self.firm_legacy_aliases(firm_id) {
            push(alias);
        }
        aliases.sort();
        aliases
    }

    /// Canonical actor id for `firm_id`: the registered/archived actor when
    /// present, otherwise a safe firm-specific legacy alias (preferring an
    /// existing venue account). Generic legacy venue actors never resolve to
    /// a firm.
    #[must_use]
    pub fn firm_actor_id(&self, firm_id: &str) -> Option<String> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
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
        } else if let Some(former) = self.bots.former_agents.get(firm_id) {
            let actor = former.actor_id.trim();
            if !actor.is_empty() && aliases.iter().any(|alias| alias == actor) {
                return Some(actor.to_string());
            }
        } else if let Some(frozen) = self.bots.frozen_agents.get(firm_id) {
            let actor = frozen.actor_id.trim();
            if !actor.is_empty() && aliases.iter().any(|alias| alias == actor) {
                return Some(actor.to_string());
            }
        }
        let preferred = canonical_actor_id(firm_id, self.firm_is_analyst(firm_id));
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

    /// Borrowing reverse lookup from an actor id or safe firm alias to its
    /// owning firm using the transient alias/actor index (with a full linear
    /// fallback only for manually mutated unindexed registries).
    #[must_use]
    pub(crate) fn firm_id_for_actor_alias_ref(&self, actor_id: &str) -> Option<&str> {
        let actor_id = actor_id.trim();
        if actor_id.is_empty() || crate::venues::is_legacy_venue_seed_actor(actor_id) {
            return None;
        }
        if let Some(firm_id) = self.agent_actor_index.get(actor_id) {
            return Some(firm_id.as_str());
        }
        if let Some(firm_id) = self.agent_alias_index.get(actor_id) {
            return Some(firm_id.as_str());
        }
        // Fast negative path for non-firm actors (profiles, contacts, house
        // desks, quiet counterparties, external sector) so public label/tape
        // aggregation never scans the full registry for them.
        if is_known_non_agent_actor(actor_id) || actor_id.starts_with("bot:") {
            return None;
        }
        // Fallback for direct registry mutation in tests/legacy tools.
        if let Some((firm_id, _)) = self
            .bots
            .bots
            .iter()
            .find(|(_, bot)| bot.actor_id.trim() == actor_id)
        {
            return Some(firm_id.as_str());
        }
        if let Some((firm_id, _)) = self
            .bots
            .former_agents
            .iter()
            .find(|(_, former)| former.actor_id.trim() == actor_id)
        {
            return Some(firm_id.as_str());
        }
        self.bots
            .bots
            .keys()
            .chain(self.bots.former_agents.keys())
            .chain(self.bots.frozen_agents.keys())
            .find(|firm_id| {
                actor_id == firm_id.as_str()
                    || actor_id == canonical_actor_id(firm_id, false)
                    || actor_id == firm_prefix_alias(firm_id)
                    || (self.firm_is_analyst(firm_id)
                        && actor_id == canonical_actor_id(firm_id, true))
            })
            .map(String::as_str)
    }

    /// Reverse lookup from an actor id or safe firm alias to its owning firm
    /// using the transient alias/actor index (with a full linear fallback only
    /// for manually mutated unindexed registries).
    #[must_use]
    pub fn firm_id_for_actor_alias(&self, actor_id: &str) -> Option<String> {
        self.firm_id_for_actor_alias_ref(actor_id)
            .map(str::to_string)
    }
}
