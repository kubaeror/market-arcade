//! Public generated-agent directory and profile read models (Task T29).
//!
//! Public data only: generated identity/strategy metadata, lifecycle status,
//! tenure and bounded public-tape stats. Never exposes private balances,
//! orders, watchlists, scenarios or raw internal actor ids.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use super::accounts::{canonical_actor_id, firm_prefix_alias};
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
    /// T32 personality metadata: strategy style.
    #[serde(default)]
    pub strategy_style: String,
    /// T32 personality metadata: risk tolerance in bps.
    #[serde(default)]
    pub risk_tolerance_bps: i64,
    /// T32 personality metadata: planning horizon in ticks.
    #[serde(default)]
    pub horizon_ticks: u32,
    /// Career tier (`1..=5`).
    #[serde(default)]
    pub career_tier: u8,
    /// Lifetime promotions.
    #[serde(default)]
    pub promotions: u32,
    /// Lifetime demotions.
    #[serde(default)]
    pub demotions: u32,
    /// Bounded public reputation scalar (`-1000..=1000`).
    #[serde(default)]
    pub reputation: i64,
    /// Bounded public trust scalar in bps (`0..=10_000`).
    #[serde(default = "super::default_trust_bps")]
    pub trust_bps: i64,
    /// Parent firm id for spin-offs, when any.
    #[serde(default)]
    pub parent_firm_id: Option<String>,
    /// Spin-off lineage root id (canonical id for independent firms).
    #[serde(default)]
    pub lineage_root_id: String,
    /// Bounded old names/slugs still resolving to this stable firm id.
    #[serde(default)]
    pub aliases: Vec<String>,
    /// Bounded rebrand audit history.
    #[serde(default)]
    pub rebrand_history: Vec<super::AgentRebrandRecord>,
    /// Bounded career audit history.
    #[serde(default)]
    pub career_history: Vec<super::AgentCareerEvent>,
    /// Bounded NPC-vs-NPC rivalries involving this firm.
    #[serde(default)]
    pub npc_rivalries: Vec<crate::world_events::state::NpcRivalryView>,
    /// Bounded NPC-vs-NPC challenges involving this firm.
    #[serde(default)]
    pub npc_challenges: Vec<crate::world_events::state::NpcChallengeView>,
    /// Narrative faction metadata id when narratives are enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction_id: Option<String>,
    /// Narrative faction display name when narratives are enabled.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub faction_name: Option<String>,
    /// T56 sponsor/ownership/league-prize contracts involving this firm.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sponsorships: Vec<crate::realism::SponsorContractView>,
    /// T56 public analyst forecast track record (analyst firms with tracked
    /// T44 forecasts).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub analyst_track_record: Option<crate::realism::AnalystTrackRecordView>,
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

fn bounded_tail<T: Clone>(items: &[T], cap: usize) -> Vec<T> {
    let start = items.len().saturating_sub(cap);
    items[start..].to_vec()
}

struct ResolvedAgent<'a> {
    bot: Option<&'a BotFirm>,
    former: Option<&'a FormerAgent>,
}

struct AgentDirectorySeed {
    id: String,
    slug: String,
    name: String,
    archetype: String,
    tagline: String,
    bio: String,
    initials: String,
    status: AgentStatus,
}

struct RawRecentPrint {
    tape_id: u64,
    world_time_ms: i64,
    sku: String,
    qty: u64,
    unit_price_cents: i64,
    gross_cents: i64,
    venue: String,
    role: String,
    counterparty_actor: String,
}

#[derive(Default)]
struct TapeAggregate {
    stats: AgentPublicStats,
    skus: BTreeSet<String>,
    recent: Vec<RawRecentPrint>,
}

impl World {
    fn resolve_agent<'a>(&'a self, firm_id: &str) -> Option<ResolvedAgent<'a>> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        if firm_id.is_empty() {
            return None;
        }
        let bot = self.bots.bots.get(firm_id);
        let former = self.bots.former_agents.get(firm_id);
        let frozen = self.bots.frozen_agents.get(firm_id);
        let has_content = self.leagues.content.firm(firm_id).is_some()
            || self
                .leagues
                .content
                .analysts
                .iter()
                .any(|analyst| analyst.id == firm_id);
        if bot.is_none() && former.is_none() {
            if self.bots.initialized
                || !self.bots.bots.is_empty()
                || !self.bots.former_agents.is_empty()
                || !self.bots.frozen_agents.is_empty()
            {
                if frozen.is_none() || !has_content {
                    return None;
                }
            } else if !has_content {
                return None;
            }
        }
        Some(ResolvedAgent { bot, former })
    }

    fn agent_status_for_view(&self, firm_id: &str) -> (AgentStatus, bool, Option<i64>, i64, u8) {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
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
        let is_content_analyst = self
            .leagues
            .content
            .analysts
            .iter()
            .any(|analyst| analyst.id == firm_id);
        if let Some(frozen) = self.bots.frozen_agents.get(firm_id) {
            let capital_tier = self
                .leagues
                .content
                .firm(firm_id)
                .map_or(1, |firm| firm.capital_tier.max(1));
            return (
                frozen.status,
                frozen.is_analyst || is_content_analyst,
                Some(frozen.archived_at_ms),
                0,
                capital_tier,
            );
        }
        (AgentStatus::Active, is_content_analyst, None, 0, 1)
    }

    fn content_alias_map(&self) -> BTreeMap<String, String> {
        let mut aliases = BTreeMap::new();
        for firm in &self.leagues.content.firms {
            aliases
                .entry(firm.id.clone())
                .or_insert_with(|| firm.id.clone());
            aliases
                .entry(canonical_actor_id(&firm.id, false))
                .or_insert_with(|| firm.id.clone());
            aliases
                .entry(firm_prefix_alias(&firm.id))
                .or_insert_with(|| firm.id.clone());
        }
        for analyst in &self.leagues.content.analysts {
            let actor = canonical_actor_id(&analyst.id, true);
            aliases.entry(actor).or_insert_with(|| analyst.id.clone());
            aliases
                .entry(analyst.id.clone())
                .or_insert_with(|| analyst.id.clone());
        }
        aliases
    }

    fn resolve_tape_actor_firm(
        &self,
        actor_id: &str,
        content_aliases: &BTreeMap<String, String>,
    ) -> Option<String> {
        self.firm_id_for_actor_alias(actor_id)
            .or_else(|| content_aliases.get(actor_id).cloned())
    }

    fn record_tape_aggregate(
        aggregate: &mut TapeAggregate,
        entry: &crate::tape::TapeEntry,
        role: &str,
        counterparty_actor: &str,
    ) {
        aggregate.stats.prints = aggregate.stats.prints.saturating_add(1);
        aggregate.stats.volume_cents = aggregate
            .stats
            .volume_cents
            .saturating_add(entry.gross_cents);
        if role == "buyer" {
            aggregate.stats.buy_cents = aggregate.stats.buy_cents.saturating_add(entry.gross_cents);
        }
        if role == "seller" {
            aggregate.stats.sell_cents =
                aggregate.stats.sell_cents.saturating_add(entry.gross_cents);
        }
        aggregate.skus.insert(entry.sku.clone());
        aggregate.stats.last_print_ms = Some(
            aggregate
                .stats
                .last_print_ms
                .map_or(entry.world_time_ms, |old| old.max(entry.world_time_ms)),
        );
        if aggregate.recent.len() < MAX_RECENT_PRINTS {
            aggregate.recent.push(RawRecentPrint {
                tape_id: entry.id,
                world_time_ms: entry.world_time_ms,
                sku: entry.sku.clone(),
                qty: entry.qty,
                unit_price_cents: entry.unit_price_cents,
                gross_cents: entry.gross_cents,
                venue: entry.venue.as_str().to_string(),
                role: role.to_string(),
                counterparty_actor: counterparty_actor.to_string(),
            });
        }
    }

    /// Single-pass tape aggregate keyed by resolved firm id; bounded recent
    /// print storage per firm and one alias lookup per side.
    fn collect_agent_tape_map(&self) -> BTreeMap<String, TapeAggregate> {
        let content_aliases = self.content_alias_map();
        let mut map: BTreeMap<String, TapeAggregate> = BTreeMap::new();
        for entry in self.tape.entries.iter().rev() {
            let buyer_firm = self.resolve_tape_actor_firm(&entry.buyer_id, &content_aliases);
            let seller_firm = self.resolve_tape_actor_firm(&entry.seller_id, &content_aliases);
            if let (Some(buyer), Some(seller)) = (&buyer_firm, &seller_firm)
                && buyer == seller
            {
                let aggregate = map.entry(buyer.clone()).or_default();
                aggregate.stats.prints = aggregate.stats.prints.saturating_add(1);
                aggregate.stats.volume_cents = aggregate
                    .stats
                    .volume_cents
                    .saturating_add(entry.gross_cents);
                aggregate.stats.buy_cents =
                    aggregate.stats.buy_cents.saturating_add(entry.gross_cents);
                aggregate.stats.sell_cents =
                    aggregate.stats.sell_cents.saturating_add(entry.gross_cents);
                aggregate.skus.insert(entry.sku.clone());
                aggregate.stats.last_print_ms = Some(
                    aggregate
                        .stats
                        .last_print_ms
                        .map_or(entry.world_time_ms, |old| old.max(entry.world_time_ms)),
                );
                if aggregate.recent.len() < MAX_RECENT_PRINTS {
                    aggregate.recent.push(RawRecentPrint {
                        tape_id: entry.id,
                        world_time_ms: entry.world_time_ms,
                        sku: entry.sku.clone(),
                        qty: entry.qty,
                        unit_price_cents: entry.unit_price_cents,
                        gross_cents: entry.gross_cents,
                        venue: entry.venue.as_str().to_string(),
                        role: "buyer".to_string(),
                        counterparty_actor: entry.seller_id.clone(),
                    });
                }
                continue;
            }
            if let Some(firm_id) = buyer_firm {
                let aggregate = map.entry(firm_id).or_default();
                Self::record_tape_aggregate(aggregate, entry, "buyer", &entry.seller_id);
            }
            if let Some(firm_id) = seller_firm {
                let aggregate = map.entry(firm_id).or_default();
                Self::record_tape_aggregate(aggregate, entry, "seller", &entry.buyer_id);
            }
        }
        map
    }

    fn tape_aggregate_to_view(
        &self,
        aggregate: Option<&TapeAggregate>,
    ) -> (AgentPublicStats, Vec<AgentPublicPrintView>) {
        let Some(aggregate) = aggregate else {
            return (AgentPublicStats::default(), Vec::new());
        };
        let mut stats = aggregate.stats.clone();
        stats.skus = aggregate
            .skus
            .iter()
            .take(MAX_PUBLIC_SKUS)
            .cloned()
            .collect();
        let mut recent: Vec<AgentPublicPrintView> = aggregate
            .recent
            .iter()
            .map(|raw| AgentPublicPrintView {
                tape_id: raw.tape_id,
                world_time_ms: raw.world_time_ms,
                sku: raw.sku.clone(),
                item_name: self.item_display_name(&raw.sku),
                qty: raw.qty,
                unit_price_cents: raw.unit_price_cents,
                gross_cents: raw.gross_cents,
                venue: raw.venue.clone(),
                role: raw.role.clone(),
                counterparty_name: crate::economy::public_actor_label(
                    self,
                    &raw.counterparty_actor,
                ),
            })
            .collect();
        recent.sort_by(|a, b| {
            b.world_time_ms
                .cmp(&a.world_time_ms)
                .then_with(|| b.tape_id.cmp(&a.tape_id))
        });
        recent.truncate(MAX_RECENT_PRINTS);
        (stats, recent)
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

    #[allow(clippy::too_many_lines)]
    fn build_agent_public_profile(
        &self,
        firm_id: &str,
        now_ms: i64,
        public_stats: AgentPublicStats,
        recent_prints: Vec<AgentPublicPrintView>,
    ) -> Option<AgentPublicProfileView> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        let resolved = self.resolve_agent(firm_id)?;
        let profile = self.firm_profile(firm_id)?;
        let (status, is_analyst, became_former_at_ms, joined_at_ms, capital_tier) =
            self.agent_status_for_view(firm_id);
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
        let (
            strategy_style,
            risk_tolerance_bps,
            horizon_ticks,
            career_tier,
            promotions,
            demotions,
            reputation,
            trust_bps,
            parent_firm_id,
            lineage_root_id,
            aliases,
            rebrand_history,
            career_history,
        ) = if let Some(bot) = resolved.bot {
            (
                bot.strategy_style.clone(),
                bot.risk_tolerance_bps,
                bot.horizon_ticks,
                bot.career_tier.clamp(1, super::MAX_CAREER_TIER),
                bot.promotions,
                bot.demotions,
                bot.reputation.clamp(-1_000, 1_000),
                bot.trust_bps.clamp(0, 10_000),
                bot.parent_firm_id.clone(),
                if bot.lineage_root_id.trim().is_empty() {
                    bot.id.clone()
                } else {
                    bot.lineage_root_id.clone()
                },
                Self::agent_alias_list(&bot.former_names, &bot.former_slugs, &bot.rebrand_history),
                bounded_tail(&bot.rebrand_history, super::MAX_REBRAND_HISTORY),
                bounded_tail(&bot.career_history, super::MAX_CAREER_EVENTS),
            )
        } else if let Some(former) = resolved.former {
            (
                former.strategy_style.clone(),
                former.risk_tolerance_bps,
                former.horizon_ticks,
                former.career_tier.clamp(1, super::MAX_CAREER_TIER),
                former.promotions,
                former.demotions,
                former.reputation.clamp(-1_000, 1_000),
                former.trust_bps.clamp(0, 10_000),
                former.parent_firm_id.clone(),
                if former.lineage_root_id.trim().is_empty() {
                    former.id.clone()
                } else {
                    former.lineage_root_id.clone()
                },
                Self::agent_alias_list(
                    &former.former_names,
                    &former.former_slugs,
                    &former.rebrand_history,
                ),
                bounded_tail(&former.rebrand_history, super::MAX_REBRAND_HISTORY),
                bounded_tail(&former.career_history, super::MAX_CAREER_EVENTS),
            )
        } else {
            let (style, risk_tol, horizon) =
                super::personality_metadata_for_id(&profile.id, &profile.archetype);
            (
                style,
                risk_tol,
                horizon,
                1,
                0,
                0,
                0,
                super::default_trust_bps(),
                None,
                profile.id.clone(),
                Vec::new(),
                Vec::new(),
                Vec::new(),
            )
        };
        let (strategy_style, risk_tolerance_bps, horizon_ticks) =
            if strategy_style.trim().is_empty() || risk_tolerance_bps <= 0 || horizon_ticks == 0 {
                let (style, risk_tol, horizon) =
                    super::personality_metadata_for_id(&profile.id, &profile.archetype);
                (
                    if strategy_style.trim().is_empty() {
                        style
                    } else {
                        strategy_style
                    },
                    if risk_tolerance_bps <= 0 {
                        risk_tol
                    } else {
                        risk_tolerance_bps
                    },
                    if horizon_ticks == 0 {
                        horizon
                    } else {
                        horizon_ticks
                    },
                )
            } else {
                (strategy_style, risk_tolerance_bps, horizon_ticks)
            };
        let (faction_id, faction_name) = self.firm_faction_metadata(&profile.id);
        let sponsorships = self.sponsor_contracts_for_firm(&profile.id);
        let analyst_track_record = if self.realism_enabled() {
            self.analyst_track_records_view()
                .records
                .into_iter()
                .find(|record| record.firm_id == profile.id)
        } else {
            None
        };
        Some(AgentPublicProfileView {
            id: profile.id.clone(),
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
            strategy_style,
            risk_tolerance_bps: risk_tolerance_bps.clamp(1_000, 9_000),
            horizon_ticks: horizon_ticks.clamp(4, 2_880),
            career_tier: career_tier.clamp(1, super::MAX_CAREER_TIER),
            promotions,
            demotions,
            reputation: reputation.clamp(-1_000, 1_000),
            trust_bps: trust_bps.clamp(0, 10_000),
            parent_firm_id,
            lineage_root_id,
            aliases,
            rebrand_history,
            career_history,
            npc_rivalries: self.npc_rivalries_for_firm(&profile.id, 6),
            npc_challenges: self.npc_challenges_for_firm(&profile.id, 6),
            faction_id,
            faction_name,
            sponsorships,
            analyst_track_record,
        })
    }

    fn agent_alias_list(
        former_names: &[String],
        former_slugs: &[String],
        history: &[super::AgentRebrandRecord],
    ) -> Vec<String> {
        let mut aliases: Vec<String> = Vec::new();
        let mut push = |value: &str| {
            let value = value.trim();
            if !value.is_empty() && !aliases.iter().any(|existing| existing == value) {
                aliases.push(value.to_string());
            }
        };
        for record in history {
            push(&record.old_name);
            push(&record.old_slug);
        }
        for name in former_names {
            push(name);
        }
        for slug in former_slugs {
            push(slug);
        }
        aliases.truncate(16);
        aliases
    }

    /// Public agent profile view for an active or archived firm. Returns
    /// `None` for unknown ids/actors.
    #[must_use]
    pub fn agent_public_profile(
        &self,
        firm_id: &str,
        now_ms: i64,
    ) -> Option<AgentPublicProfileView> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        self.resolve_agent(firm_id)?;
        let aliases = self.firm_actor_aliases(firm_id);
        let (public_stats, recent_prints) = self.agent_public_tape(&aliases);
        self.build_agent_public_profile(firm_id, now_ms, public_stats, recent_prints)
    }

    fn directory_seed(&self, firm_id: &str) -> Option<AgentDirectorySeed> {
        let canonical = self.canonical_firm_id(firm_id);
        let firm_id = canonical.as_str();
        let resolved = self.resolve_agent(firm_id)?;
        let profile = self.firm_profile(firm_id)?;
        let (status, _, _, _, _) = self.agent_status_for_view(firm_id);
        let (slug, name) = if let Some(bot) = resolved.bot {
            (
                if bot.slug.is_empty() {
                    bot.id.to_ascii_lowercase()
                } else {
                    bot.slug.clone()
                },
                bot.name.clone(),
            )
        } else if let Some(former) = resolved.former {
            (
                if former.slug.is_empty() {
                    former.id.to_ascii_lowercase()
                } else {
                    former.slug.clone()
                },
                former.name.clone(),
            )
        } else {
            (firm_id.to_ascii_lowercase(), profile.name.clone())
        };
        Some(AgentDirectorySeed {
            id: profile.id,
            slug,
            name,
            archetype: profile.archetype,
            tagline: profile.tagline,
            bio: profile.bio,
            initials: profile.initials,
            status,
        })
    }

    /// Stable-cursor generated-agent directory page. Lightweight metadata
    /// filtering/cursors run over all ids; tape aggregates are computed once
    /// in a single pass and full profile views are built only for the page.
    #[must_use]
    #[allow(clippy::too_many_lines)]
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
        let mut filtered: Vec<AgentDirectorySeed> = Vec::new();
        for firm_id in ids {
            let Some(seed) = self.directory_seed(&firm_id) else {
                continue;
            };
            if let Some(archetype) = &archetype
                && seed.archetype.to_ascii_lowercase() != *archetype
            {
                continue;
            }
            if let Some(status) = &status_filter {
                let matches = match status.as_str() {
                    "all" => true,
                    "active" => seed.status.as_str() == "active",
                    "former" => !seed.status.is_active(),
                    other => seed.status.as_str() == other,
                };
                if !matches {
                    continue;
                }
            }
            if let Some(needle) = &needle {
                let aliases: Vec<String> = self
                    .bots
                    .bots
                    .get(&seed.id)
                    .map(|bot| {
                        bot.former_names
                            .iter()
                            .chain(bot.former_slugs.iter())
                            .cloned()
                            .collect()
                    })
                    .or_else(|| {
                        self.bots.former_agents.get(&seed.id).map(|former| {
                            former
                                .former_names
                                .iter()
                                .chain(former.former_slugs.iter())
                                .cloned()
                                .collect()
                        })
                    })
                    .unwrap_or_default();
                let matches = [
                    seed.id.as_str(),
                    seed.slug.as_str(),
                    seed.name.as_str(),
                    seed.archetype.as_str(),
                    seed.tagline.as_str(),
                    seed.bio.as_str(),
                    seed.initials.as_str(),
                ]
                .iter()
                .map(|value| value.to_ascii_lowercase())
                .chain(aliases.into_iter().map(|value| value.to_ascii_lowercase()))
                .any(|value| value.contains(needle));
                if !matches {
                    continue;
                }
            }
            filtered.push(seed);
        }
        filtered.sort_by(|a, b| a.id.cmp(&b.id));
        let total = filtered.len();
        let page_seeds: Vec<AgentDirectorySeed> = filtered
            .into_iter()
            .filter(|seed| cursor.is_none_or(|cursor| seed.id.as_str() > cursor))
            .take(limit + 1)
            .collect();
        let has_more = page_seeds.len() > limit;
        let page_ids: Vec<String> = page_seeds
            .into_iter()
            .take(limit)
            .map(|seed| seed.id)
            .collect();
        let next_cursor = if has_more {
            page_ids.last().cloned()
        } else {
            None
        };
        let tape_map = if page_ids.is_empty() {
            BTreeMap::new()
        } else {
            self.collect_agent_tape_map()
        };
        let items: Vec<AgentPublicProfileView> = page_ids
            .into_iter()
            .filter_map(|firm_id| {
                let (public_stats, recent_prints) =
                    self.tape_aggregate_to_view(tape_map.get(&firm_id));
                self.build_agent_public_profile(
                    &firm_id,
                    self.world_time_ms,
                    public_stats,
                    recent_prints,
                )
            })
            .collect();
        AgentDirectoryPage {
            items,
            total,
            limit,
            next_cursor,
        }
    }
}
