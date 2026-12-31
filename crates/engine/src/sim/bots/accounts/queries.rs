use super::super::BotFirm;
use super::aliases::is_known_non_agent_actor;
use super::types::{AgentAccount, AgentStatus, FormerAgent, FrozenAgentMarker};
use super::{firm_profile_from_bot, firm_profile_from_former};
use crate::error::WorldError;
use crate::world::World;
use crate::world_events::content::FirmProfile;

impl World {
    /// Public account projection for a registered or archived firm.
    #[must_use]
    pub fn agent_account(&self, firm_id: &str) -> Option<AgentAccount> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        if let Some(bot) = self.bots.bots.get(firm_id) {
            let actor_id = self.firm_actor_id(firm_id)?;
            return Some(AgentAccount {
                id: bot.id.clone(),
                actor_id,
                status: bot.agent_status(),
            });
        }
        if let Some(former) = self.bots.former_agents.get(firm_id) {
            let actor_id = self
                .firm_actor_id(firm_id)
                .unwrap_or_else(|| former.actor_id.clone());
            return Some(AgentAccount {
                id: former.id.clone(),
                actor_id,
                status: former.status,
            });
        }
        if let Some(frozen) = self.bots.frozen_agents.get(firm_id) {
            return Some(AgentAccount {
                id: frozen.id.clone(),
                actor_id: frozen.actor_id.clone(),
                status: frozen.status,
            });
        }
        None
    }

    /// All registered and archived firm account projections in deterministic
    /// id order.
    #[must_use]
    pub fn agent_accounts(&self) -> Vec<AgentAccount> {
        let mut ids: Vec<String> = self
            .bots
            .bots
            .keys()
            .chain(self.bots.former_agents.keys())
            .chain(self.bots.frozen_agents.keys())
            .cloned()
            .collect();
        ids.sort();
        ids.dedup();
        ids.iter()
            .filter_map(|firm_id| self.agent_account(firm_id))
            .collect()
    }

    /// Active agent count (founders + generated active accounts).
    #[must_use]
    pub fn active_agent_count(&self) -> usize {
        self.bots
            .bots
            .values()
            .filter(|bot| bot.is_active())
            .count()
    }

    /// Archived former/bankrupt/retired agent count.
    #[must_use]
    pub fn former_agent_count(&self) -> usize {
        self.bots.former_agents.len()
    }

    /// Active generated (`firm_*`) agent count.
    #[must_use]
    pub fn generated_active_agent_count(&self) -> usize {
        self.bots
            .bots
            .values()
            .filter(|bot| bot.is_active() && bot.id.starts_with("firm_"))
            .count()
    }

    /// Archived generated (`firm_*`) agent count.
    #[must_use]
    pub fn generated_former_agent_count(&self) -> usize {
        self.bots
            .former_agents
            .values()
            .filter(|former| former.id.starts_with("firm_"))
            .count()
    }

    /// Archived former-agent tombstone by firm id.
    #[must_use]
    pub fn former_agent(&self, firm_id: &str) -> Option<&FormerAgent> {
        self.bots.former_agents.get(firm_id.trim())
    }

    /// Active firms matching one archetype, sorted by id.
    #[must_use]
    pub fn active_agent_profiles_by_archetype(&self, archetype: &str) -> Vec<FirmProfile> {
        self.active_firm_profiles()
            .into_iter()
            .filter(|firm| firm.archetype == archetype)
            .collect()
    }

    /// Active firms matching one capital tier (exact), sorted by id.
    #[must_use]
    pub fn active_agent_profiles_by_tier(&self, tier: u8) -> Vec<FirmProfile> {
        self.active_firm_profiles()
            .into_iter()
            .filter(|firm| firm.capital_tier == tier)
            .collect()
    }

    /// Archived former agents matching one archetype, sorted by id.
    #[must_use]
    pub fn former_agents_by_archetype(&self, archetype: &str) -> Vec<FormerAgent> {
        let mut formers: Vec<FormerAgent> = self
            .bots
            .former_agents
            .values()
            .filter(|former| former.archetype == archetype)
            .cloned()
            .collect();
        formers.sort_by(|a, b| a.id.cmp(&b.id));
        formers
    }

    /// Exact-actor lookup returning the live bot in `bots.bots` whose canonical
    /// `actor_id` equals `actor_id`. Uses the transient actor index with a full
    /// linear fallback scan (bounded by the number of live bot firms) only for
    /// unindexed manually mutated registries; former/frozen archives never
    /// match.
    ///
    /// A stale index entry (possible only via direct registry corruption) is
    /// trusted for the lookup and yields `None` instead of falling back to a
    /// scan. Venue accounts sharing a `bot_` prefix deliberately stay on the
    /// fallback path because manually inserted unindexed bot firms can also own
    /// venue accounts.
    #[must_use]
    pub(crate) fn bot_firm_for_actor(&self, actor_id: &str) -> Option<&BotFirm> {
        if let Some(firm_id) = self.agent_actor_index.get(actor_id) {
            return self
                .bots
                .bots
                .get(firm_id)
                .filter(|bot| bot.actor_id == actor_id);
        }
        if is_known_non_agent_actor(actor_id) || crate::venues::is_legacy_venue_seed_actor(actor_id)
        {
            return None;
        }
        self.bots.bots.values().find(|bot| bot.actor_id == actor_id)
    }

    /// Adds `delta` to the live bot firm matching `actor_id` without allocating
    /// an owned firm id. Mirrors [`Self::bot_firm_for_actor`] lookup semantics.
    pub(crate) fn adjust_bot_external_inflow(&mut self, actor_id: &str, delta: i64) -> bool {
        if let Some(firm_id) = self.agent_actor_index.get(actor_id).map(String::as_str) {
            let Some(bot) = self.bots.bots.get_mut(firm_id) else {
                return false;
            };
            if bot.actor_id != actor_id {
                return false;
            }
            bot.external_inflow_cents = bot.external_inflow_cents.saturating_add(delta);
            return true;
        }
        if is_known_non_agent_actor(actor_id) || crate::venues::is_legacy_venue_seed_actor(actor_id)
        {
            return false;
        }
        self.bots
            .bots
            .values_mut()
            .find(|bot| bot.actor_id == actor_id)
            .is_some_and(|bot| {
                bot.external_inflow_cents = bot.external_inflow_cents.saturating_add(delta);
                true
            })
    }

    /// Firm id of the live bot whose canonical `actor_id` equals `actor_id`
    /// (exact match; aliases are handled by [`Self::firm_id_for_actor_alias`]).
    #[must_use]
    pub(crate) fn bot_firm_id_for_actor(&self, actor_id: &str) -> Option<String> {
        self.bot_firm_for_actor(actor_id).map(|bot| bot.id.clone())
    }

    /// Whether `actor_id` is the canonical actor id of one bot firm currently
    /// present in `bots.bots`. Uses the transient actor index with a full linear
    /// fallback scan (bounded by the number of live bot firms) only for
    /// unindexed manually mutated registries.
    #[must_use]
    pub(crate) fn is_registered_bot_actor(&self, actor_id: &str) -> bool {
        self.bot_firm_for_actor(actor_id).is_some()
    }

    /// Durable frozen marker for a retired/bankrupt archive (independent of
    /// the prunable public tombstone).
    #[must_use]
    pub fn frozen_agent(&self, firm_id: &str) -> Option<&FrozenAgentMarker> {
        self.bots.frozen_agents.get(firm_id.trim())
    }

    /// Whether an actor belongs to a firm/archive account that is no longer
    /// active. Resolves canonical actors and legacy aliases alike.
    #[must_use]
    pub fn firm_actor_is_inactive(&self, actor_id: &str) -> bool {
        let actor_id = actor_id.trim();
        if actor_id.is_empty() {
            return false;
        }
        if let Some(firm_id) = self.firm_id_for_actor_alias_ref(actor_id) {
            if let Some(frozen) = self.bots.frozen_agents.get(firm_id) {
                return !frozen.status.is_active();
            }
            if let Some(former) = self.bots.former_agents.get(firm_id) {
                return !former.status.is_active();
            }
            if let Some(bot) = self.bots.bots.get(firm_id) {
                return !bot.agent_status().is_active()
                    || self.leagues.bankrupt_firms.contains(firm_id);
            }
            return false;
        }
        // Direct actor matches (including inactive/unindexed/pruned markers).
        self.bots
            .bots
            .values()
            .any(|bot| bot.actor_id.trim() == actor_id && !bot.agent_status().is_active())
            || self
                .bots
                .former_agents
                .values()
                .any(|former| former.actor_id.trim() == actor_id && !former.status.is_active())
            || self
                .bots
                .frozen_agents
                .values()
                .any(|frozen| frozen.actor_id.trim() == actor_id && !frozen.status.is_active())
    }

    /// Central venue/scheduler inactive-actor guard. Profiles must not be
    /// retired and archived/bankrupt/retired agent actors are rejected.
    ///
    /// # Errors
    ///
    /// Returns [`WorldError::ProfileRetired`] when the actor cannot act.
    pub fn ensure_actor_can_act(&self, actor_id: &str) -> Result<(), WorldError> {
        if let Some(profile) = self.profile(actor_id) {
            if profile.retired {
                return Err(WorldError::ProfileRetired);
            }
            return Ok(());
        }
        if self.firm_actor_is_inactive(actor_id) {
            return Err(WorldError::ProfileRetired);
        }
        Ok(())
    }

    /// Lifecycle status label for any resolvable firm (`active`, `former`,
    /// `bankrupt`, `retired`) or `None` for unknown ids.
    #[must_use]
    pub fn firm_status(&self, firm_id: &str) -> Option<AgentStatus> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        if let Some(frozen) = self.bots.frozen_agents.get(firm_id) {
            return Some(frozen.status);
        }
        if let Some(bot) = self.bots.bots.get(firm_id) {
            if self.leagues.bankrupt_firms.contains(firm_id) {
                return Some(AgentStatus::Bankrupt);
            }
            return Some(bot.agent_status());
        }
        if let Some(former) = self.bots.former_agents.get(firm_id) {
            return Some(former.status);
        }
        self.leagues.content.firm(firm_id).map(|_| {
            if self.leagues.bankrupt_firms.contains(firm_id) {
                AgentStatus::Bankrupt
            } else {
                AgentStatus::Active
            }
        })
    }

    /// Whether `firm_id` currently resolves to an active agent/content firm.
    #[must_use]
    pub fn firm_is_active(&self, firm_id: &str) -> bool {
        let trimmed = firm_id.trim();
        if trimmed.is_empty() {
            return false;
        }
        if let Some(frozen) = self.bots.frozen_agents.get(trimmed) {
            return frozen.status.is_active();
        }
        if let Some(bot) = self.bots.bots.get(trimmed) {
            return !self.leagues.bankrupt_firms.contains(trimmed)
                && bot.agent_status().is_active();
        }
        if let Some(former) = self.bots.former_agents.get(trimmed) {
            return former.status.is_active();
        }
        if self.leagues.content.firm(trimmed).is_some() {
            return !self.leagues.bankrupt_firms.contains(trimmed);
        }
        let canonical = self.canonical_firm_id(trimmed);
        if canonical == trimmed {
            return false;
        }
        self.firm_status(&canonical)
            .is_some_and(AgentStatus::is_active)
    }

    /// Resolves a firm profile from active registry, archive or content.
    /// Active/registered agents take precedence over static content.
    #[must_use]
    pub fn firm_profile(&self, firm_id: &str) -> Option<FirmProfile> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        if let Some(bot) = self.bots.bots.get(firm_id) {
            return Some(firm_profile_from_bot(bot));
        }
        if let Some(former) = self.bots.former_agents.get(firm_id) {
            return Some(firm_profile_from_former(former));
        }
        if self.bots.frozen_agents.contains_key(firm_id) {
            if let Some(content) = self.leagues.content.firm(firm_id) {
                return Some(content.clone());
            }
            let frozen = self.bots.frozen_agents.get(firm_id)?;
            return Some(FirmProfile {
                id: frozen.id.clone(),
                name: if frozen.name.trim().is_empty() {
                    frozen.id.clone()
                } else {
                    frozen.name.clone()
                },
                archetype: String::new(),
                initials: String::new(),
                avatar_color: String::new(),
                tagline: String::new(),
                bio: String::new(),
                home_categories: Vec::new(),
                risk_profile: String::new(),
                capital_tier: 1,
                voice_tone: String::new(),
            });
        }
        self.leagues.content.firm(firm_id).cloned()
    }

    /// Whether any active firm profile exists without cloning the registry.
    #[must_use]
    pub fn has_active_firm_profiles(&self) -> bool {
        if self.bots.bots.is_empty() && self.bots.former_agents.is_empty() && !self.bots.initialized
        {
            return self
                .leagues
                .content
                .firms
                .iter()
                .any(|firm| !self.leagues.bankrupt_firms.contains(&firm.id));
        }
        self.bots.bots.values().any(|bot| {
            bot.agent_status().is_active() && !self.leagues.bankrupt_firms.contains(&bot.id)
        })
    }

    /// Active firm profiles for dynamic views. Falls back to static content
    /// only when the agent ecosystem has never been initialized/seeded.
    #[must_use]
    pub fn active_firm_profiles(&self) -> Vec<FirmProfile> {
        if self.bots.bots.is_empty() && self.bots.former_agents.is_empty() && !self.bots.initialized
        {
            let mut firms: Vec<FirmProfile> = self
                .leagues
                .content
                .firms
                .iter()
                .filter(|firm| !self.leagues.bankrupt_firms.contains(&firm.id))
                .cloned()
                .collect();
            firms.sort_by(|a, b| a.id.cmp(&b.id));
            return firms;
        }
        let mut firms: Vec<FirmProfile> = self
            .bots
            .bots
            .values()
            .filter(|bot| {
                bot.agent_status().is_active() && !self.leagues.bankrupt_firms.contains(&bot.id)
            })
            .map(firm_profile_from_bot)
            .collect();
        firms.sort_by(|a, b| a.id.cmp(&b.id));
        firms
    }

    /// Active agent firm ids matching any archetype in `archetypes`, sorted.
    #[must_use]
    pub fn active_agent_ids_by_archetypes(&self, archetypes: &[&str]) -> Vec<String> {
        if self.bots.bots.is_empty() && self.bots.former_agents.is_empty() && !self.bots.initialized
        {
            let mut ids: Vec<String> = self
                .leagues
                .content
                .firms
                .iter()
                .filter(|firm| {
                    archetypes.contains(&firm.archetype.as_str())
                        && !self.leagues.bankrupt_firms.contains(&firm.id)
                })
                .map(|firm| firm.id.clone())
                .collect();
            ids.sort();
            return ids;
        }
        let mut ids: Vec<String> = self
            .bots
            .bots
            .values()
            .filter(|bot| {
                bot.agent_status().is_active()
                    && archetypes.contains(&bot.archetype.as_str())
                    && !self.leagues.bankrupt_firms.contains(&bot.id)
            })
            .map(|bot| bot.id.clone())
            .collect();
        ids.sort();
        ids
    }

    /// Public firm display name resolved from registry/archive/content.
    #[must_use]
    pub fn firm_display_name(&self, firm_id: &str) -> String {
        let trimmed = firm_id.trim();
        if let Some(bot) = self.bots.bots.get(trimmed) {
            if !bot.name.trim().is_empty() {
                return bot.name.clone();
            }
            return firm_id.to_string();
        }
        if let Some(former) = self.bots.former_agents.get(trimmed) {
            if !former.name.trim().is_empty() {
                return former.name.clone();
            }
            return firm_id.to_string();
        }
        if let Some(firm) = self.leagues.content.firm(trimmed) {
            if !firm.name.trim().is_empty() {
                return firm.name.clone();
            }
            return firm_id.to_string();
        }
        if let Some(firm) = self.firm_profile(firm_id)
            && !firm.name.trim().is_empty()
        {
            return firm.name;
        }
        firm_id.to_string()
    }

    /// Home categories for a firm from registry/archive/content.
    #[must_use]
    pub fn firm_home_categories(&self, firm_id: &str) -> Vec<String> {
        self.firm_profile(firm_id)
            .map_or_else(Vec::new, |firm| firm.home_categories)
    }
}
