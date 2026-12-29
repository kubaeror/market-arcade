//! Isolated per-firm agent accounts, canonical firm actor resolver, bounded
//! alias indexes and compact former-agent archives.
//!
//! Every registered simulation firm owns a unique canonical actor id
//! (`bot_<firm_id>`, analysts `bot_analyst_<firm_id>`) and its own venue
//! wallets/inventory/orders. Generic legacy venue seed actors
//! (`bot_collector`, `bot_flipper`, `bot_whale`, `bot_sniper`) stay standalone
//! participants and are never aliases of a firm.

use serde::{Deserialize, Serialize};

use super::BotFirm;
use crate::error::WorldError;
use crate::world::World;
use crate::world_events::content::FirmProfile;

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

    /// Stable lowercase status label used by public profiles/directory.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Active => "active",
            Self::Former => "former",
            Self::Bankrupt => "bankrupt",
            Self::Retired => "retired",
        }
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

/// Compact tombstone/archive record for a retired or bankrupt firm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FormerAgent {
    /// Firm id.
    pub id: String,
    /// Canonical actor id retained for old tape/ledger/league references.
    pub actor_id: String,
    /// Public display name.
    pub name: String,
    /// Archetype id.
    pub archetype: String,
    /// Identity slug.
    #[serde(default)]
    pub slug: String,
    /// Initials.
    #[serde(default)]
    pub initials: String,
    /// Avatar color.
    #[serde(default)]
    pub avatar_color: String,
    /// Tagline.
    #[serde(default)]
    pub tagline: String,
    /// Bio.
    #[serde(default)]
    pub bio: String,
    /// Bounded strategy traits.
    #[serde(default)]
    pub strategy_traits: Vec<String>,
    /// Bounded home categories.
    #[serde(default)]
    pub home_categories: Vec<String>,
    /// Risk profile.
    #[serde(default)]
    pub risk_profile: String,
    /// Capital tier.
    #[serde(default)]
    pub capital_tier: u8,
    /// Immutable archived status (`former`, `bankrupt`, `retired`).
    pub status: AgentStatus,
    /// Whether this record is an analyst desk firm.
    #[serde(default)]
    pub is_analyst: bool,
    /// Registration timestamp.
    #[serde(default)]
    pub joined_at_ms: i64,
    /// Timestamp the firm became former.
    pub became_former_at_ms: i64,
    /// Timestamp the record entered the bounded archive.
    pub archived_at_ms: i64,
    /// Spin-off parent firm id when applicable.
    #[serde(default)]
    pub parent_firm_id: Option<String>,
    /// Initial capital basis at registration.
    #[serde(default)]
    pub initial_capital_cents: i64,
    /// Cumulative tracked external inflow.
    #[serde(default)]
    pub external_inflow_cents: i64,
    /// Realized `PnL` at archive time.
    #[serde(default)]
    pub realized_pnl_cents: i64,
    /// Cumulative fees paid.
    #[serde(default)]
    pub fees_cents: i64,
    /// Bounded focus SKUs (never unbounded).
    #[serde(default)]
    pub focus_skus: Vec<String>,
    /// Last action tick when known.
    #[serde(default)]
    pub last_action_tick: Option<u64>,
    /// T32 personality strategy style metadata.
    #[serde(default)]
    pub strategy_style: String,
    /// T32 personality risk tolerance metadata in bps.
    #[serde(default)]
    pub risk_tolerance_bps: i64,
    /// T32 personality planning horizon metadata in ticks.
    #[serde(default)]
    pub horizon_ticks: u32,
    /// Career tier at archive time.
    #[serde(default)]
    pub career_tier: u8,
    /// Lifetime promotions at archive time.
    #[serde(default)]
    pub promotions: u32,
    /// Lifetime demotions at archive time.
    #[serde(default)]
    pub demotions: u32,
    /// Reputation at archive time.
    #[serde(default)]
    pub reputation: i64,
    /// Trust scalar at archive time.
    #[serde(default = "super::default_trust_bps")]
    pub trust_bps: i64,
    /// Spin-off lineage root id.
    #[serde(default)]
    pub lineage_root_id: String,
    /// Spin-off generation.
    #[serde(default)]
    pub spin_off_generation: u8,
    /// Bounded old brand names retained for alias resolution.
    #[serde(default)]
    pub former_names: Vec<String>,
    /// Bounded old slugs retained for alias resolution.
    #[serde(default)]
    pub former_slugs: Vec<String>,
    /// Bounded rebrand audit history.
    #[serde(default)]
    pub rebrand_history: Vec<super::AgentRebrandRecord>,
    /// Bounded career audit history.
    #[serde(default)]
    pub career_history: Vec<super::AgentCareerEvent>,
}

/// Durable compact frozen marker retained after an archived public tombstone
/// is pruned, ensuring a retired/bankrupt identity can never become active
/// again (and is never reactivated by static content fallback).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FrozenAgentMarker {
    /// Firm id.
    pub id: String,
    /// Canonical actor id.
    pub actor_id: String,
    /// Public display name retained for labels after tombstone pruning.
    #[serde(default)]
    pub name: String,
    /// Immutable frozen status.
    pub status: AgentStatus,
    /// Whether analyst aliases apply.
    #[serde(default)]
    pub is_analyst: bool,
    /// Archive timestamp used for deterministic bounded pruning.
    #[serde(default)]
    pub archived_at_ms: i64,
}

/// Deferred replenishment slot created when an agent retires/bankrupts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PendingReplenish {
    /// Archetype slot to replenish.
    pub archetype: String,
    /// Tick index at which the slot becomes eligible for replenishment.
    pub due_tick: u64,
    /// Originating former firm id for deterministic ordering.
    pub former_id: String,
}

impl BotFirm {
    /// Typed lifecycle status for this firm.
    #[must_use]
    pub fn agent_status(&self) -> AgentStatus {
        AgentStatus::from_bot_status(&self.status)
    }
}

/// Known non-agent actor ids that can never be a bot firm's canonical actor.
fn is_known_non_agent_actor(actor_id: &str) -> bool {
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

pub(super) fn firm_profile_from_bot(bot: &BotFirm) -> FirmProfile {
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

pub(super) fn firm_profile_from_former(former: &FormerAgent) -> FirmProfile {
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

impl FormerAgent {
    /// Builds the compact archive record from one live bot firm.
    #[must_use]
    pub fn from_bot(bot: &BotFirm, status: AgentStatus, became_former_at_ms: i64) -> Self {
        let mut focus = bot.focus_skus.clone();
        focus.truncate(8);
        Self {
            id: bot.id.clone(),
            actor_id: bot.actor_id.clone(),
            name: bot.name.clone(),
            archetype: bot.archetype.clone(),
            slug: bot.slug.clone(),
            initials: bot.initials.clone(),
            avatar_color: bot.avatar_color.clone(),
            tagline: bot.tagline.clone(),
            bio: bot.bio.clone(),
            strategy_traits: bot.strategy_traits.clone(),
            home_categories: bot.home_categories.clone(),
            risk_profile: bot.risk_profile.clone(),
            capital_tier: bot.capital_tier.max(1),
            status,
            is_analyst: bot.is_analyst || bot.archetype == "analyst",
            joined_at_ms: bot.joined_at_ms,
            became_former_at_ms,
            archived_at_ms: became_former_at_ms,
            parent_firm_id: bot.parent_firm_id.clone(),
            initial_capital_cents: bot.initial_capital_cents,
            external_inflow_cents: bot.external_inflow_cents,
            realized_pnl_cents: bot.realized_pnl_cents,
            fees_cents: bot.fees_cents,
            focus_skus: focus,
            last_action_tick: bot.memory.last_action_tick,
            strategy_style: bot.strategy_style.clone(),
            risk_tolerance_bps: bot.risk_tolerance_bps,
            horizon_ticks: bot.horizon_ticks,
            career_tier: bot.career_tier.max(1),
            promotions: bot.promotions,
            demotions: bot.demotions,
            reputation: bot.reputation,
            trust_bps: bot.trust_bps,
            lineage_root_id: bot.lineage_root_id.clone(),
            spin_off_generation: bot.spin_off_generation,
            former_names: bot.former_names.clone(),
            former_slugs: bot.former_slugs.clone(),
            rebrand_history: bot.rebrand_history.clone(),
            career_history: bot.career_history.clone(),
        }
    }
}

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

    fn firm_legacy_aliases(&self, firm_id: &str) -> Vec<String> {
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

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use domain::catalog::parse_catalog;
    use domain::content::{CONTENT_FILES, parse_content};
    use domain::enums::Difficulty;

    use super::*;
    use crate::sim::bots::BotFirm;
    use crate::world::initialize_new_world;

    const T0: i64 = 1_700_006_400_000;

    fn test_world() -> World {
        let data_dir =
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/curated");
        let catalog_text =
            std::fs::read_to_string(data_dir.join("catalog.json")).expect("read curated catalog");
        let catalog = parse_catalog(&catalog_text).expect("catalog parses");
        let documents = CONTENT_FILES
            .into_iter()
            .map(|stem| {
                let path = data_dir.join("content").join(format!("{stem}.json"));
                let text = std::fs::read_to_string(&path)
                    .unwrap_or_else(|err| panic!("read {}: {err}", path.display()));
                (stem.to_string(), text)
            })
            .collect::<BTreeMap<_, _>>();
        let content = parse_content(&documents).expect("content parses");
        let config = content.config.clone();
        let mut world = initialize_new_world(&catalog, &content, &config, 730, T0).expect("world");
        world.ensure_bots_initialized(T0);
        world
    }

    #[test]
    fn bot_firm_id_for_actor_indexes_exact_active_lookup_with_fallback() {
        let mut world = test_world();
        let bot = world
            .bots
            .bots
            .values()
            .find(|bot| bot.is_active() && bot.archetype != "market_maker")
            .cloned()
            .expect("active bot");
        assert_eq!(
            world.bot_firm_id_for_actor(&bot.actor_id),
            Some(bot.id.clone())
        );
        assert_eq!(
            world.bot_firm_id_for_actor(&bot.id),
            None,
            "firm id is not an exact actor id"
        );
        assert!(world.is_registered_bot_actor(&bot.actor_id));
        assert_eq!(world.agent_actor_index.get(&bot.actor_id), Some(&bot.id));
        assert_eq!(
            world.firm_id_for_actor_alias(&bot.id).as_deref(),
            Some(bot.id.as_str())
        );

        for (firm_id, actor_id) in [
            ("firm_manual_helper_a32", "bot_manual_helper_a32"),
            ("firm_custom_helper_a32", "custom_manual_helper_a32"),
        ] {
            let bot = BotFirm {
                id: firm_id.to_string(),
                actor_id: actor_id.to_string(),
                name: firm_id.to_string(),
                archetype: "flipper".to_string(),
                status: "active".to_string(),
                ..BotFirm::default()
            };
            world.bots.bots.insert(firm_id.to_string(), bot);
            assert_eq!(
                world.bot_firm_id_for_actor(actor_id),
                Some(firm_id.to_string())
            );
            assert!(world.is_registered_bot_actor(actor_id));
        }

        let profile = world
            .create_profile("Helper Trader", Difficulty::Standard, None, T0)
            .expect("profile")
            .id;
        assert_eq!(world.bot_firm_id_for_actor(&profile), None);
        for non_bot in [
            "bot_collector",
            "bot_whale",
            "contact_someone",
            "vault_house",
            "unknown_helper_actor",
        ] {
            assert_eq!(world.bot_firm_id_for_actor(non_bot), None);
            assert!(!world.is_registered_bot_actor(non_bot));
        }

        let actor = bot.actor_id.clone();
        assert!(world.retire_agent(&bot.id, T0 + 1_000));
        assert!(world.bots.former_agents.contains_key(&bot.id));
        assert_eq!(world.bot_firm_id_for_actor(&actor), None);
        assert!(!world.is_registered_bot_actor(&actor));
        assert_eq!(
            world.firm_id_for_actor_alias(&actor).as_deref(),
            Some(bot.id.as_str())
        );

        // A stale/corrupted index entry is trusted and rejected without a
        // linear fallback scan.
        world.agent_actor_index.insert(
            "stale_missing_firm_actor".to_string(),
            "missing_firm".to_string(),
        );
        assert_eq!(
            world.bot_firm_id_for_actor("stale_missing_firm_actor"),
            None
        );
        world
            .agent_actor_index
            .insert("stale_mismatched_actor".to_string(), bot.id.clone());
        assert_eq!(world.bot_firm_id_for_actor("stale_mismatched_actor"), None);
    }
}
