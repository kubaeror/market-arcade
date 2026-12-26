//! Public generated-agent directory and profile read models (Task T29).
//!
//! Public data only: generated identity/strategy metadata, lifecycle status,
//! tenure and bounded public-tape stats. Never exposes private balances,
//! orders, watchlists, scenarios or raw internal actor ids.

use std::collections::BTreeSet;

use serde::{Deserialize, Serialize};

use super::{AgentStatus, BotFirm, FormerAgent};
use crate::world::World;

/// Bounded public-tape summary for one agent/firm.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentPublicStats {
    /// Public prints involving the agent.
    pub prints: u64,
    /// Gross public volume in cents.
    pub volume_cents: i64,
    /// Gross public buy volume in cents.
    pub buy_cents: i64,
    /// Gross public sell volume in cents.
    pub sell_cents: i64,
    /// Latest public print timestamp, when any.
    #[serde(default)]
    pub last_print_ms: Option<i64>,
    /// SKUs traded (bounded to 12 entries).
    #[serde(default)]
    pub skus: Vec<String>,
}

/// One recent public print row with public counterparty label only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentPublicPrintView {
    /// Global Tape print id.
    pub tape_id: u64,
    /// Public print game time.
    pub world_time_ms: i64,
    /// Traded SKU.
    pub sku: String,
    /// Catalog display name.
    pub item_name: String,
    /// Units traded.
    pub qty: u64,
    /// Unit price in cents.
    pub unit_price_cents: i64,
    /// Gross notional in cents.
    pub gross_cents: i64,
    /// Venue id.
    pub venue: String,
    /// Agent role (`buyer` or `seller`).
    pub role: String,
    /// Public counterparty display label (never a raw id).
    pub counterparty_name: String,
}

/// Public generated-agent profile view for active and archived agents.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentPublicProfileView {
    /// Firm id.
    pub id: String,
    /// Identity slug.
    pub slug: String,
    /// Public display name.
    pub name: String,
    /// Archetype id.
    pub archetype: String,
    /// Human-readable archetype label.
    pub archetype_label: String,
    /// Initials.
    pub initials: String,
    /// Avatar color.
    pub avatar_color: String,
    /// Tagline.
    pub tagline: String,
    /// Bio.
    pub bio: String,
    /// Bounded strategy traits.
    #[serde(default)]
    pub strategy_traits: Vec<String>,
    /// Home categories.
    #[serde(default)]
    pub home_categories: Vec<String>,
    /// Risk profile.
    pub risk_profile: String,
    /// Capital tier.
    pub capital_tier: u8,
    /// Lifecycle status (`active`, `former`, `bankrupt`, `retired`).
    pub status: String,
    /// Whether the agent is archived/former.
    pub is_former: bool,
    /// Whether this is an analyst firm.
    #[serde(default)]
    pub is_analyst: bool,
    /// Registration timestamp (0 when legacy/unknown).
    #[serde(default)]
    pub joined_at_ms: i64,
    /// Timestamp the agent became former, when archived.
    #[serde(default)]
    pub became_former_at_ms: Option<i64>,
    /// Public tenure in milliseconds (clamped at zero).
    pub tenure_ms: i64,
    /// Public tape summary.
    pub public_stats: AgentPublicStats,
    /// Recent public prints (up to 8, newest first).
    pub recent_prints: Vec<AgentPublicPrintView>,
}

/// Public agent directory query parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AgentDirectoryQuery {
    /// Case-insensitive search across id/slug/name/archetype/tagline/bio.
    pub query: Option<String>,
    /// Optional archetype filter.
    pub archetype: Option<String>,
    /// Optional status filter (`active`, `former`, `bankrupt`, `retired`,
    /// `all`).
    pub status: Option<String>,
    /// Page size (clamped by callers; 0 behaves as default 20).
    pub limit: usize,
    /// Exclusive id cursor for stable tie-break pagination.
    pub cursor: Option<String>,
}

impl Default for AgentDirectoryQuery {
    fn default() -> Self {
        Self {
            query: None,
            archetype: None,
            status: None,
            limit: 20,
            cursor: None,
        }
    }
}

/// One stable-cursor directory page.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct AgentDirectoryPage {
    /// Page items sorted by id ascending.
    pub items: Vec<AgentPublicProfileView>,
    /// Total filtered entries ignoring the cursor.
    pub total: usize,
    /// Effective page limit.
    pub limit: usize,
    /// Cursor for the next page, when more items remain.
    #[serde(default)]
    pub next_cursor: Option<String>,
}

const MAX_PUBLIC_SKUS: usize = 12;
const MAX_RECENT_PRINTS: usize = 8;

struct ResolvedAgent<'a> {
    bot: Option<&'a BotFirm>,
    former: Option<&'a FormerAgent>,
}

impl World {
    fn resolve_agent<'a>(&'a self, firm_id: &str) -> Option<ResolvedAgent<'a>> {
        let firm_id = firm_id.trim();
        if firm_id.is_empty() {
            return None;
        }
        let bot = self.bots.bots.get(firm_id);
        let former = self.bots.former_agents.get(firm_id);
        if bot.is_none()
            && former.is_none()
            && (self.bots.initialized
                || !self.bots.bots.is_empty()
                || !self.bots.former_agents.is_empty())
        {
            return None;
        }
        if bot.is_none() && former.is_none() && self.leagues.content.firm(firm_id).is_none() {
            return None;
        }
        Some(ResolvedAgent { bot, former })
    }

    fn agent_status_for_view(&self, firm_id: &str) -> (AgentStatus, bool, Option<i64>, i64, u8) {
        if let Some(bot) = self.bots.bots.get(firm_id) {
            let status = if self.leagues.bankrupt_firms.contains(firm_id) {
                AgentStatus::Bankrupt
            } else {
                bot.agent_status()
            };
            let became = bot.became_former_at_ms.or_else(|| {
                if status.is_active() {
                    None
                } else {
                    Some(bot.joined_at_ms)
                }
            });
            return (
                status,
                bot.is_analyst || bot.archetype == "analyst",
                became,
                bot.joined_at_ms,
                bot.capital_tier.max(1),
            );
        }
        if let Some(former) = self.bots.former_agents.get(firm_id) {
            return (
                former.status,
                former.is_analyst || former.archetype == "analyst",
                Some(former.became_former_at_ms),
                former.joined_at_ms,
                former.capital_tier.max(1),
            );
        }
        let is_analyst = self
            .leagues
            .content
            .analysts
            .iter()
            .any(|analyst| analyst.id == firm_id);
        (AgentStatus::Active, is_analyst, None, 0, 1)
    }

    fn agent_public_tape(
        &self,
        aliases: &[String],
    ) -> (AgentPublicStats, Vec<AgentPublicPrintView>) {
        let mut stats = AgentPublicStats::default();
        let mut sku_set = BTreeSet::new();
        let mut recent = Vec::new();
        for entry in self.tape.entries.iter().rev() {
            let is_buyer = aliases.iter().any(|alias| alias == &entry.buyer_id);
            let is_seller = aliases.iter().any(|alias| alias == &entry.seller_id);
            if !is_buyer && !is_seller {
                continue;
            }
            stats.prints = stats.prints.saturating_add(1);
            stats.volume_cents = stats.volume_cents.saturating_add(entry.gross_cents);
            if is_buyer {
                stats.buy_cents = stats.buy_cents.saturating_add(entry.gross_cents);
            }
            if is_seller {
                stats.sell_cents = stats.sell_cents.saturating_add(entry.gross_cents);
            }
            sku_set.insert(entry.sku.clone());
            stats.last_print_ms = Some(
                stats
                    .last_print_ms
                    .map_or(entry.world_time_ms, |old| old.max(entry.world_time_ms)),
            );
            if recent.len() < MAX_RECENT_PRINTS {
                let (role, counterparty_actor) = if is_buyer {
                    ("buyer", entry.seller_id.as_str())
                } else {
                    ("seller", entry.buyer_id.as_str())
                };
                recent.push(AgentPublicPrintView {
                    tape_id: entry.id,
                    world_time_ms: entry.world_time_ms,
                    sku: entry.sku.clone(),
                    item_name: self.item_display_name(&entry.sku),
                    qty: entry.qty,
                    unit_price_cents: entry.unit_price_cents,
                    gross_cents: entry.gross_cents,
                    venue: entry.venue.as_str().to_string(),
                    role: role.to_string(),
                    counterparty_name: crate::economy::public_actor_label(self, counterparty_actor),
                });
            }
        }
        stats.skus = sku_set.into_iter().take(MAX_PUBLIC_SKUS).collect();
        recent.sort_by(|a, b| {
            b.world_time_ms
                .cmp(&a.world_time_ms)
                .then_with(|| b.tape_id.cmp(&a.tape_id))
        });
        recent.truncate(MAX_RECENT_PRINTS);
        (stats, recent)
    }

    /// Plan-review compatible alias for [`Self::agent_public_profile`].
    #[must_use]
    pub fn agent_public_profile_view(
        &self,
        firm_id: &str,
        now_ms: i64,
    ) -> Option<AgentPublicProfileView> {
        self.agent_public_profile(firm_id, now_ms)
    }

    /// Public agent profile view for an active or archived firm. Returns
    /// `None` for unknown ids/actors.
    #[must_use]
    pub fn agent_public_profile(
        &self,
        firm_id: &str,
        now_ms: i64,
    ) -> Option<AgentPublicProfileView> {
        let firm_id = firm_id.trim();
        let resolved = self.resolve_agent(firm_id)?;
        let profile = self.firm_profile(firm_id)?;
        let (status, is_analyst, became_former_at_ms, joined_at_ms, capital_tier) =
            self.agent_status_for_view(firm_id);
        let aliases = self.firm_actor_aliases(firm_id);
        let (public_stats, recent_prints) = self.agent_public_tape(&aliases);
        let (slug, strategy_traits, tagline, bio, risk_profile, initials, avatar_color) =
            if let Some(bot) = resolved.bot {
                (
                    if bot.slug.is_empty() {
                        bot.id.to_ascii_lowercase()
                    } else {
                        bot.slug.clone()
                    },
                    bot.strategy_traits.clone(),
                    bot.tagline.clone(),
                    bot.bio.clone(),
                    bot.risk_profile.clone(),
                    bot.initials.clone(),
                    bot.avatar_color.clone(),
                )
            } else if let Some(former) = resolved.former {
                (
                    if former.slug.is_empty() {
                        former.id.to_ascii_lowercase()
                    } else {
                        former.slug.clone()
                    },
                    former.strategy_traits.clone(),
                    former.tagline.clone(),
                    former.bio.clone(),
                    former.risk_profile.clone(),
                    former.initials.clone(),
                    former.avatar_color.clone(),
                )
            } else {
                (
                    firm_id.to_ascii_lowercase(),
                    Vec::new(),
                    profile.tagline.clone(),
                    profile.bio.clone(),
                    profile.risk_profile.clone(),
                    profile.initials.clone(),
                    profile.avatar_color.clone(),
                )
            };
        let archetype_label = self
            .leagues
            .content
            .archetype_name(&profile.archetype)
            .unwrap_or(profile.archetype.as_str())
            .to_string();
        let tenure_ms = if joined_at_ms > 0 {
            now_ms.saturating_sub(joined_at_ms).max(0)
        } else {
            0
        };
        Some(AgentPublicProfileView {
            id: profile.id,
            slug,
            name: profile.name,
            archetype: profile.archetype,
            archetype_label,
            initials,
            avatar_color,
            tagline,
            bio,
            strategy_traits,
            home_categories: profile.home_categories,
            risk_profile,
            capital_tier,
            status: status.as_str().to_string(),
            is_former: !status.is_active(),
            is_analyst,
            joined_at_ms,
            became_former_at_ms,
            tenure_ms,
            public_stats,
            recent_prints,
        })
    }

    /// Stable-cursor generated-agent directory page. Filters are applied
    /// before cursor/limit; ids are unique and sorted ascending.
    #[must_use]
    pub fn agent_directory(&self, query: &AgentDirectoryQuery) -> AgentDirectoryPage {
        let limit = query.limit.clamp(1, 500);
        let needle = query
            .query
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let archetype = query
            .archetype
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let status_filter = query
            .status
            .as_deref()
            .map(|value| value.trim().to_ascii_lowercase())
            .filter(|value| !value.is_empty());
        let cursor = query
            .cursor
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty());

        let mut ids: BTreeSet<String> = self.bots.bots.keys().cloned().collect();
        ids.extend(self.bots.former_agents.keys().cloned());
        if self.bots.bots.is_empty() && self.bots.former_agents.is_empty() && !self.bots.initialized
        {
            ids.extend(
                self.leagues
                    .content
                    .firms
                    .iter()
                    .map(|firm| firm.id.clone()),
            );
        }
        let mut filtered = Vec::new();
        for firm_id in ids {
            let Some(view) = self.agent_public_profile(&firm_id, self.world_time_ms) else {
                continue;
            };
            if let Some(archetype) = &archetype
                && view.archetype.to_ascii_lowercase() != *archetype
            {
                continue;
            }
            if let Some(status) = &status_filter {
                let matches = match status.as_str() {
                    "all" => true,
                    "active" => view.status == "active",
                    "former" => view.is_former,
                    other => view.status == other,
                };
                if !matches {
                    continue;
                }
            }
            if let Some(needle) = &needle {
                let haystack = [
                    view.id.as_str(),
                    view.slug.as_str(),
                    view.name.as_str(),
                    view.archetype.as_str(),
                    view.tagline.as_str(),
                    view.bio.as_str(),
                    view.initials.as_str(),
                ]
                .join(" ")
                .to_ascii_lowercase();
                if !haystack.contains(needle) {
                    continue;
                }
            }
            filtered.push(view);
        }
        filtered.sort_by(|a, b| a.id.cmp(&b.id));
        let total = filtered.len();
        let start_items: Vec<AgentPublicProfileView> = filtered
            .into_iter()
            .filter(|item| cursor.is_none_or(|cursor| item.id.as_str() > cursor))
            .collect();
        let has_more = start_items.len() > limit;
        let mut items: Vec<AgentPublicProfileView> = start_items.into_iter().take(limit).collect();
        let next_cursor = if has_more {
            items.last().map(|item| item.id.clone())
        } else {
            None
        };
        items.shrink_to_fit();
        AgentDirectoryPage {
            items,
            total,
            limit,
            next_cursor,
        }
    }
}
